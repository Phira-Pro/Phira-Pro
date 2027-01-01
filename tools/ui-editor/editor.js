(() => {
  'use strict';
  const $=id=>document.getElementById(id), $$=q=>[...document.querySelectorAll(q)];
  const cmd=key=>document.querySelector((key==='page'?'.tabs ':'')+'[data-cmd="'+key+'"]');
  const {clamp,constrain,check}=Studio;
  const esc=escapeHtml;
  const draftKey='phira.studio.v1';
  let project=Studio.create(), current='home', selected=project.pages[0].nodes.at(-1).id;
  let preview=false, tool='pointer', zoom=0, offset={x:0,y:0}, grid=false, snap=true;
  let scale=1, padX=0, padY=0, query, drag, held=false, assetTarget=null, toastTimer, editing=null;
  const undo=[],redo=[];
  const session=()=>({selected:null,index:0,order:0,search:'',empty:false,history:[]});
  let state=session(), restore=null, copied=null;
  const page=()=>project.pages.find(p=>p.id===current);
  const layer=()=>page().nodes.find(n=>n.id===selected);
  const uid=prefix=>prefix+Math.random().toString(36).slice(2,11);
  const isField=t=>['INPUT','TEXTAREA','SELECT'].includes(t?.tagName);
  function toast(text) {
    clearTimeout(toastTimer);
    $('toast').textContent=text;
    $('toast').hidden=false;
    toastTimer=setTimeout(()=>$('toast').hidden=true,2900);
  }
  function saved(ok=true) {
    $('saved').classList.toggle('warn',!ok);
    $('saved').textContent=ok?'已自动保存至本机':'自动保存不可用，请另存工程';
  }
  function save() {
    try {localStorage.setItem(draftKey,JSON.stringify(project));saved();}
    catch {saved(false);}
  }
  function snapshot() {
    // Image strings are immutable. Shallow-copy the table for the undo stack.
    const {images,...design}=project;
    return {design:JSON.stringify(design),images:{...images},current,selected};
  }
  function prune() {
    const used=new Set();
    for(const b of project.pages) {
      used.add(b.backdrop);
      for(const n of b.nodes) if(n.kind==='image') used.add(n.image);
    }
    for(const id of Object.keys(project.images)) if(!used.has(id)) delete project.images[id];
  }
  function commit(before,render=true) {
    prune();
    if(before.design!==snapshot().design) {
      undo.push(before);
      if(undo.length>50) undo.shift();
      redo.length=0;
      save();
    }
    if(render) paint();
    else buttons();
  }
  function change(fn) {
    const before=snapshot();
    fn();
    commit(before);
  }
  function loadSnapshot(s) {
    project={...JSON.parse(s.design),images:s.images};
    current=s.current; selected=s.selected;
    editing=null;
  }
  function travel(from,to) {
    if(!from.length) return;
    to.push(snapshot());
    loadSnapshot(from.pop());
    paint(); save();
  }
  function setProject(p) {
    project=p;current='home';selected=page().nodes.at(-1)?.id;
    undo.length=redo.length=0;
    editing=null;state=session();copied=null;assetTarget=null;
    fit();paint();save();
  }
  function buttons() {
    cmd('undo').disabled=!undo.length;
    cmd('redo').disabled=!redo.length;
    for(const k of ['pointer','hand','grid','snap','properties','page']) {
      const active={pointer:tool==='pointer',hand:tool==='hand',grid,snap,properties:!!layer(),page:!layer()}[k];
      cmd(k).classList.toggle('on',active);
      cmd(k).setAttribute('aria-pressed',active);
    }
    const n=layer(),index=page().nodes.indexOf(n);
    cmd('lower').disabled=!n||n.locked||index===0;
    cmd('raise').disabled=!n||n.locked||index===page().nodes.length-1;
    cmd('delete').disabled=cmd('duplicate').disabled=!n||n.locked;
    $('lock').innerHTML=n?.locked?icon('unlock')+'解锁':icon('lock')+'锁定';
    $('quick').hidden=!n||preview;
    $('backdrop').classList.toggle('on',!n);
    $('workspace').classList.toggle('pan',!preview&&(tool==='hand'||held));
    $('stage').classList.toggle('grid',!preview&&grid);
  }
  function panels() {
    $('title').textContent=project.name;
    $('pages').innerHTML=project.pages.slice(0,2).map(b=>
      `<button data-page="${b.id}" class="${current===b.id?'on':''}">${icon(b.id)}${esc(b.name)}</button>`).join('')+
      (project.pages.length>2?`<select id="sub" aria-label="选择子页面"><option value="" disabled ${!current.startsWith('page')?'selected':''}>子页面</option>${project.pages.slice(2).map(b=>`<option value="${b.id}" ${current===b.id?'selected':''}>${esc(b.name)}</option>`).join('')}</select>`:'')+
      `<button data-cmd="addPage" class="icon" title="新建子页面">${icon('plus')}</button>`;
    $('count').textContent=page().nodes.length;
    $('layers').innerHTML=[...page().nodes].reverse().map(n=>`
      <div class="layer ${n.id===selected?'on':''} ${n.hidden?'dim':''}" data-layer="${n.id}">
        <button class="select" draggable="true" title="${esc(n.name)}">${icon(n.kind)}<span>${esc(n.name||Studio.types[n.kind])}</span></button>
        <button class="mini ${n.locked?'visible':''}" data-layer-action="locked" title="${n.locked?'解锁':'锁定'}">${icon(n.locked?'lock':'unlock')}</button>
        <button class="mini ${n.hidden?'visible':''}" data-layer-action="hidden" title="${n.hidden?'显示':'隐藏'}">${icon(n.hidden?'hidden':'eye')}</button>
      </div>`).join('')||'<p class="muted" style="padding:0 10px">从上方添加第一个组件</p>';
    const changed=$('inspector').dataset.owner!==(selected||current);
    $('inspector').innerHTML=inspector(project,page(),layer());
    if(changed) $('inspector').scrollTop=0;
    $('inspector').dataset.owner=selected||current;
    buttons();
  }
  function select(id) {
    selected=id;
    panels();outline();
    if(selected) $('layers').querySelector('.on')?.scrollIntoView({block:'nearest'});
  }
  function go(id) {
    current=id;
    selected=page().nodes.at(-1)?.id;
    paint();
  }
  function fit() {zoom=0;offset={x:0,y:0};}
  function layout() {
    const {clientWidth:w,clientHeight:h}=$('workspace');
    const [a,b]=$('ratio').value.split('/').map(Number);
    const ratio=a/b;
    const fitWidth=Math.min(w-(preview?24:68),(h-(preview?24:160))*ratio);
    const width=Math.max(100,preview||!zoom?fitWidth:1280*zoom);
    const height=width/ratio;
    scale=Math.min(width/1280,height/720);
    padX=(width-1280*scale)/2;
    padY=(height-720*scale)/2;
    const x=preview?0:offset.x, y=preview?0:offset.y-6;
    Object.assign($('frame').style,{width:width+'px',height:height+'px',transform:`translate(calc(-50% + ${x}px),calc(-50% + ${y}px))`});
    $('stage').style.transform=`translate(${padX}px,${padY}px) scale(${scale})`;
    $('zoom').textContent=Math.round(width/12.8)+'%';
    $('frameSize').textContent=`1280 × ${Math.round(1280/ratio)}`;
    $('frameName').textContent=page().name+(page().active?'':' · 导出时使用原生页面');
    outline();
  }
  function outline(guides=[]) {
    const n=layer(), el=$('selection');
    el.replaceChildren();
    if(!n||n.locked||n.hidden||preview||tool==='hand'||held) return;
    const b=document.createElement('div');
    b.className='bounds';
    Object.assign(b.style,Preview.box(padX+n.x*scale,padY+n.y*scale,n.w*scale,n.h*scale));
    for(const d of ['nw','n','ne','e','se','s','sw','w']) {
      if(d.length===1 && (n.w*scale<34||n.h*scale<26)) continue;
      const handle=document.createElement('i');
      handle.dataset.handle=d;
      Object.assign(handle.style,{cursor:d+'-resize',left:d.includes('w')?'0':d.includes('e')?'100%':'50%',
        top:d.includes('n')?'0':d.includes('s')?'100%':'50%'});
      b.append(handle);
    }
    const label=document.createElement('label');
    label.textContent=`${n.w} × ${n.h}`;
    b.append(label);el.append(b);
    for(const [axis,value] of guides) {
      const guide=document.createElement('div');
      guide.className='guide';
      Object.assign(guide.style,axis==='x'?{left:(padX+value*scale)+'px',height:'100%',width:'1px'}:
        {top:(padY+value*scale)+'px',width:'100%',height:'1px'});
      el.append(guide);
    }
  }
  function paint() {
    query=Preview.draw(project,page(),state,preview);
    if(!preview) panels();
    layout();
  }
  function add(kind,point,image) {
    if(kind==='image'&&!image) return picture('new',point);
    const nodes=page().nodes;
    if(nodes.length>=50) return toast('每页最多 50 个组件');
    if(kind==='list'&&nodes.some(n=>n.kind==='list')) return toast('每页只能放一个谱面列表');
    const n=Studio.node(kind,uid('n'));
    if(kind==='image') n.image=image;
    if(kind==='button' && current==='library') {n.action='play';n.text='开始游玩';}
    if(point) {n.x=point.x-n.w/2;n.y=point.y-n.h/2;}
    constrain(n);
    tool='pointer';
    nodes.push(n);selected=n.id;
  }
  // Layer operations
  function reorder(id,index) {
    const nodes=page().nodes, i=nodes.findIndex(n=>n.id===id);
    if(i<0||nodes[i].locked||index<0||index>=nodes.length||index===i) return;
    change(()=>{nodes.splice(index,0,nodes.splice(i,1)[0]);selected=id;});
  }
  function modify(action) {
    const n=layer(),nodes=page().nodes;
    if(!n || (n.locked&&!['lock','unhide'].includes(action))) return;
    if(action==='raise'||action==='lower') return reorder(n.id,nodes.indexOf(n)+(action==='raise'?1:-1));
    change(()=>{
      if(action==='delete') {
        const index=nodes.indexOf(n);
        nodes.splice(index,1);
        selected=nodes[Math.min(index,nodes.length-1)]?.id;
      }
      if(action==='duplicate') {
        if(n.kind==='list'||nodes.length>=50) return toast('当前图层无法继续复制');
        const copy={...n,id:uid('n'),name:n.name.slice(0,44)+' 副本',x:n.x+16,y:n.y+16};
        constrain(copy);nodes.push(copy);selected=copy.id;
      }
      if(action==='lock') n.locked=!n.locked;
      if(action==='unhide') n.hidden=false;
      if(action==='bold') n.bold=!n.bold;
    });
  }
  function align(index) {
    const n=layer();
    if(n && !n.locked) change(()=>{
      if(index<3) n.x=(1280-n.w)*index/2;
      else n.y=(720-n.h)*(index-3)/2;
      constrain(n);
    });
  }
  function point(e) {
    const rect=$('stage').getBoundingClientRect();
    return {x:(e.clientX-rect.left)/scale,y:(e.clientY-rect.top)/scale};
  }
  function guide(n,key,alt,guides) {
    const span=key==='x'?'w':'h';
    const limit=key==='x'?1280:720;
    if(grid&&!alt) n[key]=Math.round(n[key]/32)*32;
    if(!snap||alt) return;
    const positions=[0,limit/2,limit];
    for(const other of page().nodes) if(!other.hidden && other!==n) {
      positions.push(other[key],other[key]+other[span],other[key]+other[span]/2);
    }
    let delta=5/scale, best;
    for(const v of positions) for(const a of [0,n[span]/2,n[span]]) {
      const d=v-(n[key]+a);
      if(Math.abs(d)<Math.abs(delta) && n[key]+d>=0 && n[key]+d+n[span]<=limit) {delta=d;best=v;}
    }
    if(best!==undefined) {n[key]+=delta;guides.push([key,best]);}
  }
  function hit(e) {
    const p=point(e);
    return [...page().nodes].reverse().find(n=>!n.hidden&&!n.locked&&p.x>=n.x&&p.x<n.x+n.w&&p.y>=n.y&&p.y<n.y+n.h);
  }
  $('workspace').addEventListener('pointerdown',e=>{
    if(preview||e.target.closest('.quick')||drag||e.button>1) return;
    const pan=tool==='hand'||held||e.button===1;
    const d=e.target.dataset.handle||'';
    const n=d?layer():hit(e);
    if(!pan&&!n) {select(null);return;}
    if(!pan&&n.id!==selected) select(n.id);
    if(pan) $('workspace').classList.add('moving');
    drag={pan,id:e.pointerId,d,x:e.clientX,y:e.clientY,offset,original:{...n},before:snapshot()};
    $('workspace').setPointerCapture(e.pointerId);
  });
  $('workspace').addEventListener('pointermove',e=>{
    if(!drag||drag.id!==e.pointerId) return;
    const {pan,x,y,offset:origin,d,original:o}=drag;
    const dx=e.clientX-x,dy=e.clientY-y;
    if(!drag.moved && Math.abs(dx)+Math.abs(dy)<2) return;
    drag.moved=true;
    if(pan) {offset={x:origin.x+dx,y:origin.y+dy};layout();return;}
    const n=layer(), guides=[];
    const [mw,mh]=Studio.minimum(n);
    const a=Math.round(dx/scale), b=Math.round(dy/scale);
    if(!d) {
      n.x=o.x+a;n.y=o.y+b;
      guide(n,'x',e.altKey,guides);guide(n,'y',e.altKey,guides);
    } else {
      if(d.includes('w')) {n.x=clamp(o.x+a,0,o.x+o.w-mw);n.w=o.x+o.w-n.x;}
      if(d.includes('n')) {n.y=clamp(o.y+b,0,o.y+o.h-mh);n.h=o.y+o.h-n.y;}
      if(d.includes('e')) n.w=clamp(o.w+a,mw,1280-o.x);
      if(d.includes('s')) n.h=clamp(o.h+b,mh,720-o.y);
    }
    constrain(n);
    const item=$('stage').querySelector('[data-id="'+selected+'"]');
    if(!item) {
      outline(guides);
      return;
    }
    if(n.kind==='list'||n.kind==='progress'||n.kind==='circle') {
      const next=Preview.layer(n,project,query,state,false);
      item.replaceWith(next);
    } else Object.assign(item.style,Preview.box(n.x,n.y,n.w,n.h));
    outline(guides);
    for(const key of ['x','y','w','h']) $('inspector').querySelector('[data-prop="'+key+'"]').value=n[key];
  });
  function finish(e,cancel=false) {
    if(!drag||e&&e.pointerId!==drag.id) return;
    $('workspace').classList.remove('moving');
    const {pan,before,moved,id}=drag;
    drag=null;
    if($('workspace').hasPointerCapture(id)) $('workspace').releasePointerCapture(id);
    if(!pan&&moved) {
      if(cancel) {loadSnapshot(before);paint();}
      else commit(before);
    }
  }
  $('workspace').addEventListener('pointerup',e=>finish(e));
  $('workspace').addEventListener('pointercancel',e=>finish(e,true));
  $('workspace').addEventListener('lostpointercapture',e=>finish(e,true));
  $('workspace').addEventListener('dblclick',e=>{
    if(preview||tool==='hand'||!layer()||e.target.closest('.quick')) return;
    const f=$('inspector').querySelector('[data-prop="text"]')||$('inspector').querySelector('[data-prop="name"]');
    if(f) { f.focus();f.select(); }
  });
  function adjustZoom(direction) {
    zoom=clamp($('frame').getBoundingClientRect().width/1280*(direction>0?1.15:1/1.15),.14,2);
    layout();
  }
  $('workspace').addEventListener('wheel',e=>{
    if(preview) return;
    e.preventDefault();adjustZoom(-e.deltaY);
  },{passive:false});
  $('tools').addEventListener('dragstart',e=>{
    const el=e.target.closest('[data-kind]');
    if(el) e.dataTransfer.setData('application/phira-component',el.dataset.kind);
  });
  $('workspace').addEventListener('dragover',e=>{
    if(!preview && e.dataTransfer.types.includes('application/phira-component')) e.preventDefault();
  });
  $('workspace').addEventListener('drop',e=>{
    e.preventDefault();
    const kind=e.dataTransfer.getData('application/phira-component');
    if(!preview && Object.hasOwn(Studio.types,kind)) change(()=>add(kind,point(e)));
  });
  $('layers').addEventListener('dragstart',e=>{
    const row=e.target.closest('[data-layer]');
    if(row) e.dataTransfer.setData('application/phira-layer',row.dataset.layer);
  });
  $('layers').addEventListener('dragover',e=>{
    if(e.dataTransfer.types.includes('application/phira-layer')) {
      e.preventDefault();
      $$('.layer.target').forEach(el=>el.classList.remove('target'));
      e.target.closest('[data-layer]')?.classList.add('target');
    }
  });
  document.addEventListener('dragend',()=>$$('.layer.target').forEach(el=>el.classList.remove('target')));
  $('layers').addEventListener('drop',e=>{
    e.preventDefault();
    const row=e.target.closest('[data-layer]');
    if(row) reorder(e.dataTransfer.getData('application/phira-layer'),page().nodes.findIndex(n=>n.id===row.dataset.layer));
  });
  // Properties
  function edit(e,final) {
    const input=e.target, key=input.dataset.prop;
    if(!key) return;
    const n=layer()||page();
    let value=input.value;
    if(!editing) editing=snapshot();
    const isHex=['bg','color','fg','accent'].includes(key);
    if(input.type==='number'||input.type==='range') {
      if(value===''&&!final) return;
      value=clamp(value===''?n[key]:Number(value),Number(input.min),Number(input.max));
      value=['duration','delay'].includes(key)?Math.round(value*10)/10:Math.round(value);
    } else if(isHex) {
      if(!/^#?[\da-f]{6}$/i.test(value)) {
        if(!final) return;
        value=n[key];
      }
      value=('#'+value.replace('#','')).toUpperCase();
    } else if(input.type==='checkbox') value=input.checked;
    if(final && n===page() && key==='name'&&!value.trim()) value='子页面';
    n[key]=value;
    if(n!==page()) constrain(n);
    query=Preview.draw(project,page(),state,false);
    layout();
    if(input.type==='range') input.nextElementSibling.value=value+'%';
    if(isHex) for(const swatch of $$('[data-prop="'+key+'"]')) {
      if(swatch!==input||final) swatch.value=n[key];
    }
    if(final) {
      const before=editing;
      editing=null;
      const redraw=input.tagName==='SELECT'||input.type==='checkbox';
      commit(before,redraw);
      if(!redraw) {
        if(key==='name') {
          const label=n===page()?document.querySelector('#sub option:checked'):document.querySelector('#layers .on .select span');
          if(label) label.textContent=n.name;
        }
        for(const f of $$('#inspector input[type=number]')) f.value=n[f.dataset.prop];
      }
    }
  }
  $('inspector').addEventListener('input',e=>edit(e,false));
  $('inspector').addEventListener('change',e=>edit(e,true));
  $('inspector').addEventListener('focusout',e=>{if(editing && e.target.dataset.prop) edit(e,true);});
  function picture(mode,position) {
    if(mode==='new'&&page().nodes.length>=50) return toast('每页最多 50 个组件');
    assetTarget={mode,position,current,selected};
    $('picture').value='';$('picture').click();
  }
  $('picture').addEventListener('change',()=>{
    if($('picture').files[0]) insertPicture($('picture').files[0]);
  });
  async function insertPicture(file) {
    const target=assetTarget;
    let bitmap;
    try {
      if(file) {
        check(['image/png','image/jpeg','image/webp'].includes(file.type) && file.size<=16*1024*1024,'请使用 16 MiB 内的 PNG、JPG 或 WebP 图片');
        bitmap=await createImageBitmap(file);
      } else {
        const sample=new Image();
        sample.src=sampleCover(0);
        await sample.decode();
        bitmap=await createImageBitmap(sample);
      }
      check(target===assetTarget && target.current===current && target.selected===selected,'编辑目标已变化，请重新选择图片');
      const max=target.mode==='background'?960:640;
      const factor=Math.min(1,max/Math.max(bitmap.width,bitmap.height));
      const canvas=document.createElement('canvas');
      canvas.width=Math.max(1,Math.round(bitmap.width*factor));
      canvas.height=Math.max(1,Math.round(bitmap.height*factor));
      canvas.getContext('2d').drawImage(bitmap,0,0,canvas.width,canvas.height);
      const raw=canvas.toDataURL('image/png').split(',')[1];
      const id=Object.keys(project.images).find(key=>project.images[key]===raw)||uid('img');
      const before=snapshot();
      try {
        project.images[id]=raw;
        if(target.mode==='new') add('image',target.position,id);
        else if(target.mode==='background') page().backdrop=id;
        else layer().image=id;
        prune();
        Studio.validate(project);
        check(JSON.stringify(project.images).length<1990000,'图片数据超过插件容量，请换用尺寸更小的图片');
        commit(before);
      } catch(e) {loadSnapshot(before);paint();throw e;}
    } catch(e) {toast(e.message);}
    finally {bitmap?.close();}
  }

  function dialog(title,body,ok,callback,focus=false) {
    const el=$('dialog');
    el.innerHTML=`<h2 id="modalTitle">${esc(title)}<button class="icon" data-cancel title="关闭">${icon('close')}</button></h2>
      <form>${body}<p class="warning" role="alert" hidden></p>
      <div class="actions">${callback?'<button class="border" type="button" data-cancel>取消</button>':''}
        <button class="primary" type="submit">${esc(ok)}</button></div></form>`;
    el.querySelectorAll('[data-cancel]').forEach(b=>b.onclick=()=>el.close());
    el.querySelector('form').onsubmit=e=>{
      e.preventDefault();
      try {callback?.(Object.fromEntries(new FormData(e.target)));el.close();}
      catch(err) {const w=el.querySelector('.warning');w.hidden=false;w.textContent=err.message;}
    };
    el.showModal();
    if(focus) {const input=el.querySelector('input');input.focus();input.select();}
  }
  const setting=(label,key,value,max)=>`<label class="setting">${label}<input name="${key}" maxlength="${max}" value="${esc(value)}" autocomplete="off"></label>`;
  const confirmChange=(title,msg,action,ok)=>dialog(title,`<p>${esc(msg)}</p>`,ok,action);
  function download(filename,data,type) {
    const link=document.createElement('a');
    link.href=URL.createObjectURL(new Blob([data],{type}));
    link.download=filename;
    document.body.append(link);link.click();link.remove();
    setTimeout(()=>URL.revokeObjectURL(link.href),10000);
  }
  function metadata(exporting) {
    const body=setting('插件名称','name',project.name,48)+setting('插件 ID','id',project.id,80)+
      setting('版本号','version',project.version,24)+setting('作者（可选）','author',project.author,48)+
      (exporting?'<p>在「设置 → 通用 → 插件管理」导入 ZIP 并启用。如果同一 ID 已安装，请先备份设置并移除旧版，或修改 ID 另存。</p>':'');
    dialog(exporting?'导出插件 · API v7':'工程信息',body,exporting?'下载插件 ZIP':'保存',values=>{
      const p=Studio.validate({...project,...values});
      const zip=exporting?Exporter.zip(p):null;
      change(()=>{project=p;});
      if(zip) download(p.id+'-v'+p.version.replace(/[^\w.-]/g,'_')+'.zip',zip,'application/zip');
    });
  }
  function help() {
    dialog('快速上手',`<ol><li>从左栏添加组件，拖动画布中的组件或边框把手。图层列表可拖动排序，顶部图层会盖住下面的图层。</li>
      <li>在右栏设置按钮动作和曲目字段。需要搜索和排序时，请在同页添加谱面列表。使用页面设置更换背景。</li>
      <li>预览使用示例谱面。导出后在支持 v7 的客户端中导入并启用 ZIP，实际游玩须在客户端内点击。</li>
      <li>通过左上角工程名菜单保存工程。可重新打开工程 JSON 和本编辑器导出的 ZIP。</li></ol>
      <h3>常用快捷键</h3>
      <p>V 选择　H 平移　0 适应窗口　P 预览<br>G 网格　S 吸附　Alt 拖动临时取消吸附<br>方向键移动 1 px，按住 Shift 移动 10 px<br>Ctrl D 复制　Delete 删除　[ / ] 调整层级<br>Ctrl C 与 Ctrl V 可跨页复制和粘贴<br>Ctrl Z 撤销　Ctrl Shift Z 重做<br>Ctrl S 保存工程　Ctrl O 打开工程</p>`,'知道了');
  }
  function newProject() {
    dialog('新建工程',`<p>当前草稿将被替换。需要保留时，请先从工程菜单保存 JSON。</p>
      <label class="row"><input type="radio" name="preset" value="starfall" checked>星落 · 首页与选曲模板</label><br>
      <label class="row"><input type="radio" name="preset" value="blank">空白工程</label>`,'新建',v=>setProject(Studio.create(v.preset==='blank')));
  }
  $('open').addEventListener('change',async()=>{
    const file=$('open').files[0];
    if(!file) return;
    try {
      check(file.size<=4*1024*1024,'工程超过 4 MiB');
      const p=Archive.open(await file.arrayBuffer());
      for(const raw of Object.values(p.images)) {
        const img=new Image();
        img.src='data:image/png;base64,'+raw;
        await img.decode();
      }
      confirmChange('打开工程','打开「'+p.name+'」会替换当前草稿，请先保存需要保留的修改。',()=>setProject(p),'打开');
    } catch(e) {toast(e.message);}
  });
  function addPage() {
    if(project.pages.length>=10) return toast('最多可创建 8 个子页面');
    dialog('添加子页面',setting('页面名称','name','子页 '+(project.pages.length-1),32)+
      '<p>添加后，可以在其他页面选中按钮，将点击动作设为此子页。</p>','添加',v=>{
      check(v.name.trim(),'请填写子页名称');
      change(()=>{
        const b=Studio.page(uid('page'),v.name);
        project.pages.push(b);current=b.id;selected=null;
      });
    },true);
  }
  // Preview navigation
  function togglePreview() {
    if(!preview) {
      if(!page().active) return toast('此页当前使用原生界面，请先在页面设置中启用接管');
      restore={current,selected};
      selected=null;
      state=session();$('empty').checked=false;
      $('tip').textContent='示例曲目仅用于预览';
    } else {
      current=restore.current;selected=restore.selected;
      state=session();
      $('tip').textContent='双击编辑文字 · 方向键微调 · 按住空格平移';
    }
    held=false;
    preview=!preview;
    document.body.classList.toggle('preview',preview);
    $('previewbar').hidden=!preview;
    paint();
  }
  function simulate(target) {
    const action=target.dataset.act||target.dataset.native;
    const c=query.chart;
    if(action==='back') {
      current=state.history.pop()||'home';
    } else if(['home','library'].includes(action)||action.startsWith('page')) {
      const next=project.pages.find(p=>p.id===action);
      if(!next?.active) return toast('在游戏中打开原生'+(next?.name||'页面'));
      if(action==='home') state.history=[];
      else if(current!==action) state.history.push(current);
      current=action;
    } else if(action==='select') state.selected=Number(target.dataset.key);
    else if(action==='next') state.index=query.index+1;
    else if(action==='prev') state.index=query.index-1;
    else if(action==='sort') {state.order=(state.order+1)%4;state.index=0;}
    else if(action==='search') {
      return dialog('搜索示例谱面',setting('曲名、曲师或等级','query',state.search,64),'搜索',v=>{
        state.search=v.query;state.index=0;paint();
      },true);
    } else if(c&&['play','detail'].includes(action)) {
      state.selected=c.key;
      return dialog(action==='play'?'预览 · 直接游玩':'预览 · 谱面详情',
        `<h3>${esc(c.name)}　${esc(c.level)}</h3><p>${esc(c.composer)}</p><p>导入游戏后，点击此按钮将${action==='play'?'直接启动本地谱面':'打开原生谱面详情'}。</p>`,'返回预览');
    } else return toast('此按钮将打开客户端的「'+Studio.actions[action]+'」');
    paint();
  }
  $('empty').onchange=e=>{state.empty=e.target.checked;state.index=0;paint();};
  function run(key) {
    if(preview) {
      if(key==='preview') togglePreview();
      if(key==='replay') paint();
      return;
    }
    switch(key) {
      case 'meta': return metadata(false);
      case 'export': return metadata(true);
      case 'help': return help();
      case 'new': return newProject();
      case 'open': $('open').value='';return $('open').click();
      case 'save': return download(project.id+'.phira.json',JSON.stringify(project,null,2),'application/json');
      case 'undo': return travel(undo,redo);
      case 'redo': return travel(redo,undo);
      case 'preview': return togglePreview();
      case 'properties': return select(layer()?.id||page().nodes.at(-1)?.id);
      case 'page': return select(null);
      case 'background': return picture('background');
      case 'sample':
        assetTarget={mode:'background',current,selected};
        return insertPicture();
      case 'replace': return picture('replace');
      case 'copy':
        if(layer()) {
          copied={...layer()};
          toast('已复制，可切换页面后按 Ctrl V 粘贴');
        }
        return;
      case 'paste': {
        if(!copied) return toast('请先选中图层并按 Ctrl C');
        const nodes=page().nodes;
        if(nodes.length>=50) return toast('每页最多 50 个组件');
        if(copied.kind==='list'&&nodes.some(n=>n.kind==='list')) return toast('每页只能放一个谱面列表');
        if(copied.image && !project.images[copied.image]) return toast('原图片已移除，请重新添加图片');
        if(!Object.hasOwn(Studio.targets(project,page()),copied.action)) return toast('当前页面不支持此按钮动作');
        return change(()=>{
          const copy={...copied,id:uid('n'),locked:false};
          if(nodes.some(n=>n.id===copied.id)) {copy.x+=16;copy.y+=16;constrain(copy);}
          nodes.push(copy);selected=copy.id;
        });
      }
      case 'addPage': return addPage();
      case 'removePage':
        return confirmChange('删除子页','指向此页面的按钮会改为返回首页。',()=>change(()=>{
          project.pages=project.pages.filter(p=>p.id!==current);
          for(const b of project.pages) for(const n of b.nodes) if(n.action===current) n.action='home';
          current='home';selected=null;
        }),'删除');
      case 'clear':
        return confirmChange('清空图层','将移除本页所有图层，保留页面背景。',()=>change(()=>{
          page().nodes=[];selected=null;
        }),'清空');
      case 'pointer':case 'hand':tool=key;break;
      case 'snap':snap=!snap;break;
      case 'grid':grid=!grid;break;
      case 'in':case 'out':return adjustZoom(key==='in'?1:-1);
      case 'fit':fit();break;
      default:return modify(key);
    }
    buttons();layout();
  }

  $('ratio').onchange=()=>{fit();layout();};
  $('pages').onchange=e=>go(e.target.value);
  function menu(show) {
    $('files').hidden=!show;
    $('file').setAttribute('aria-expanded',show);
  }
  document.addEventListener('click',e=>{
    const target=e.target;
    if(target.closest('dialog')) return;
    if(target.closest('#file')) return menu($('files').hidden);
    menu(false);
    const button=target.closest('button');
    if(button?.dataset.cmd) return run(button.dataset.cmd);
    if(preview) {
      const action=target.closest('[data-act],[data-native]');
      if(action) simulate(action);
      return;
    }
    if(!button) return;
    const data=button.dataset;
    if(data.page) return go(data.page);
    if(data.kind) return change(()=>add(data.kind));
    if(data.align!==undefined) return align(+data.align);
    if(data.textAlign) return change(()=>layer().align=data.textAlign);
    const row=button.closest('[data-layer]');
    if(row) {
      const id=row.dataset.layer;
      if(!data.layerAction) return select(id);
      change(()=>{
        const n=page().nodes.find(n=>n.id===id);
        n[data.layerAction]=!n[data.layerAction];
      });
    }
  });
  document.addEventListener('keydown',e=>{
    if($('dialog').open) return;
    const key=e.key.toLowerCase(),ctrl=e.ctrlKey||e.metaKey;
    if(drag) {
      if(key==='escape') finish(null,true);
      return;
    }
    if(isField(e.target)) {
      if(key==='enter'||key==='escape'||ctrl&&['s','o'].includes(key)) e.target.blur();
      if(!ctrl||!['s','o'].includes(key)) return;
    }
    if(preview) {
      if(key==='escape'||key==='p') togglePreview();
      return;
    }
    if(key==='escape') {menu(false);select(null);return;}
    const n=layer();
    if(!ctrl&&key===' ') {
      e.preventDefault();held=true;buttons();outline();return;
    }
    if(!ctrl&&n&&!n.locked&&['arrowup','arrowdown','arrowleft','arrowright'].includes(key)) {
      e.preventDefault();
      const step=e.shiftKey?10:1;
      return change(()=>{
        n.x+=step*((key==='arrowright')-(key==='arrowleft'));
        n.y+=step*((key==='arrowdown')-(key==='arrowup'));
        constrain(n);
      });
    }
    const hotkey=ctrl?{s:'save',o:'open',c:'copy',v:'paste',d:'duplicate',z:e.shiftKey?'redo':'undo',y:'redo'}:
      {p:'preview',v:'pointer',h:'hand',g:'grid',s:'snap',0:'fit','[':'lower',']':'raise',delete:'delete',backspace:'delete','?':'help'};
    if(Object.hasOwn(hotkey,key)) {e.preventDefault();run(hotkey[key]);}
  });
  function release() {held=false;buttons();outline();}
  document.addEventListener('keyup',e=>{if(e.key===' '&&held) release();});
  window.addEventListener('blur',()=>{if(held) release();});
  window.addEventListener('pagehide',()=>{if(editing) save();});
  $$('i[data-i]').forEach(el=>el.outerHTML=icon(el.dataset.i));
  $('tools').innerHTML=Object.entries(Studio.types).map(([kind,name])=>
    `<button data-kind="${kind}" draggable="true" title="添加${name}">${icon(kind)}${name}</button>`).join('');
  try {
    const existing=localStorage.getItem(draftKey);
    if(existing) {
      project=Studio.validate(JSON.parse(existing));
      selected=page().nodes.at(-1)?.id;
    }
    save();
  } catch {saved(false);toast('草稿未能恢复，你仍可以打开保存的工程');}
  new ResizeObserver(layout).observe($('workspace'));
  paint();
})();
