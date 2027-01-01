// Only fixed expressions, validated numbers and double-quoted string literals
// enter generated code. An imported ZIP is never a source of executable code.
const Exporter = (() => {
  const {validate,check}=Studio;
  const quote=JSON.stringify;
  const num=x=>Number(x).toFixed(5).replace(/0+$/,'').replace(/\.$/,'.0');
  const alpha=(s,a)=>s+Math.round(a*255/100).toString(16).padStart(2,'0');
  function animation(n) {
    if(n.motion==='none') return '';
    const from={
      fade:'0,0,1,0',rise:'0,24.0*k,1,0',slide:'-32.0*k,0,1,0',zoom:'0,0,0.8,0',pulse:'0,0,0.94,0.72'
    }[n.motion];
    const opts=n.motion==='pulse'?',repeat:"ping_pong",easing:"in_out_sine"':'';
    return `,animate:#{key:"${n.id}",duration:${num(n.duration)},delay:${num(n.delay)},from:[${from}]${opts}}`;
  }
  function box(n) {
    return `[ox+${num(n.x)}*k,oy+${num(n.y)}*k,${num(n.w)}*k,${num(n.h)}*k]`;
  }
  function caption(n) {
    const align={left:0,center:0.5,right:1}[n.align];
    return `,size:max(0.1,${num(n.size)}*fs),bold:${n.bold},align:[${align},0.5]`;
  }
  function binding(n) {
    const fallback=n.binding==='name'?'暂无谱面':'';
    switch(n.binding) {
      case 'count': return '""+ctx.library.count';
      case 'order': return `${quote(Studio.orders)}[s.order]`;
      case 'search': return 'ctx.search';
      default: return `(if c==() {${quote(fallback)}} else {""+c.${n.binding}})`;
    }
  }
  function button(n,common) {
    const label=quote(n.text);
    const base=`${common},id:"${n.id}",fg:"${n.fg}"${caption(n)}`;
    switch(n.action) {
      case 'play': case 'detail':
        return `if c==() {
        nodes.push(#{${base},text:"原生谱库",open:"native_library"});
    } else {
        nodes.push(#{${base},text:${label},open:"${n.action}",chart:c.key});
    }`;
      case 'search':
        return `nodes.push(#{${base},text:(if ctx.search=="" {${label}} else {ctx.search}),open:"search"});`;
      case 'sort':
        return `nodes.push(#{${base},text:(if s.order==0 {${label}} else {${quote(Studio.orders)}[s.order]})});`;
      default: {
        const target=n.action.startsWith('page') ? `open:"page",route:"${n.action}"` : `open:"${n.action}"`;
        return `nodes.push(#{${base},text:${label},${target}});`;
      }
    }
  }
  function list(n) {
    const h=(n.h-60)/n.rows-8;
    const th=Math.min(64,h-10);
    const tw=Math.round(th*1.38);
    const size=Math.min(n.size,Math.round(h*0.44));
    const titleX=tw+24;
    const width=n.w-titleX-99;
    const footer=n.h-50;
    return `let rows=[];
    for (item,i) in q.items {
        let y=i.to_float()*${num(h+8)}*k;
        let bg=if item.key==c.key { "${n.accent}" } else { "${n.color}" };
        rows.push(#{kind:"button",id:"row"+i,open:"select",chart:item.key,color:bg,
            rect:[0,y,${num(n.w)}*k,${num(h)}*k],radius:${num(n.radius)}*k});
        rows.push(#{kind:"image",image:item.cover,fit:"cover",radius:${num(Math.min(n.radius,10))}*k,
            rect:[10.0*k,y+${num((h-th)/2)}*k,${num(tw)}*k,${num(th)}*k]});
        rows.push(#{kind:"text",text:item.name,color:"${n.fg}",bold:true,align:[0,0.5],size:max(0.1,${num(size)}*fs),
            rect:[${num(titleX)}*k,y,${num(width)}*k,${num(h)}*k]});
        rows.push(#{kind:"text",text:item.level,color:"${n.fg}",align:[1,0.5],size:max(0.1,${num(Math.min(20,size))}*fs),
            rect:[${num(n.w-93)}*k,y,78.0*k,${num(h)}*k]});
    }
    if q.total==0 {
        rows.push(#{kind:"text",text:"没有匹配的谱面",color:"${n.fg}",size:22.0*fs,rect:[0,0,${num(n.w)}*k,${num(footer)}*k]});
    }
    let total=max(1,(q.total+${n.rows-1})/${n.rows});
    rows.push(#{kind:"button",text:"上一页",id:"prev",disabled:s.index==0,
        rect:[0,${num(footer)}*k,106.0*k,50.0*k],color:"${n.color}",fg:"${n.fg}",radius:12.0*k,size:19.0*fs});
    rows.push(#{kind:"text",text:""+(s.index+1)+"  /  "+total,rect:[106.0*k,${num(footer)}*k,${num(n.w-212)}*k,50.0*k],color:"${n.fg}",size:19.0*fs});
    rows.push(#{kind:"button",text:"下一页",id:"next",disabled:s.index+1>=total,
        rect:[${num(n.w-106)}*k,${num(footer)}*k,106.0*k,50.0*k],color:"${n.color}",fg:"${n.fg}",radius:12.0*k,size:19.0*fs});
    nodes.push(#{kind:"group",rect:${box(n)},children:rows,alpha:${num(n.opacity/100)}${animation(n)}});`;
  }
  function render(n) {
    if(n.kind==='list') return list(n);
    const kind=({song:'text',cover:'image'})[n.kind]||n.kind;
    const common=`kind:"${kind}",rect:${box(n)},alpha:${num(n.opacity/100)},radius:${num(n.radius)}*k${animation(n)}`;
    const base=common+`,color:"${n.color}"`;
    switch(n.kind) {
      case 'song': case 'text': {
        const text=n.kind==='song'?binding(n):quote(n.text);
        return `nodes.push(#{${base},text:${text}${caption(n)}});`;
      }
      case 'image':
        check(n.image,'请给图片图层「'+n.name+'」添加图片');
        return `nodes.push(#{${common},image:"${n.image}",fit:"${n.fit}"});`;
      case 'cover':
        return `if c!=() { nodes.push(#{${common},image:c.cover,fit:"${n.fit}"}); }`;
      case 'button': return button(n,base);
      case 'progress': return `nodes.push(#{${base},fg:"${n.fg}",value:${num(n.value/100)}});`;
      default: return `nodes.push(#{${base}});`;
    }
  }

  function background(page) {
    const base=`let full=[0,0,ctx.width,ctx.height];
    let behind=[#{kind:"rect",rect:full,color:"${page.bg}"}];`;
    if(page.backdrop==='none') return base;
    const cover=page.backdrop==='cover';
    const image=cover?'c.cover':quote(page.backdrop);
    const layer=`behind.push(#{kind:"image",rect:full,image:${image},fit:"cover"});`;
    return `${base}
    ${cover?'if c!=() { '+layer+' }':layer}
    behind.push(#{kind:"rect",rect:full,color:"${alpha(page.bg,page.shade)}",end_color:"${alpha(page.bg,page.shade*0.19)}"});`;
  }
  function pageCode(page,number,perms) {
    const nodes=page.nodes.filter(n=>!n.hidden);
    const list=nodes.find(n=>n.kind==='list');
    const sorts=nodes.filter(n=>n.kind==='button' && n.action==='sort');
    const buttons=nodes.filter(n=>n.kind==='button').map(n=>n.action);
    if(!list) check(!sorts.length && !buttons.includes('search'),'请在「'+page.name+'」添加谱面列表，或移除搜索和排序按钮');
    const songs=page.backdrop==='cover'||list||nodes.some(n=>['song','cover'].includes(n.kind))||
      buttons.some(a=>['play','detail','search'].includes(a));
    if(songs) perms.add('library.read');
    if(list||buttons.length) perms.add('navigation');
    if(nodes.some(n=>n.motion!=='none')) perms.add('ui.animation');
    const rows=list?.rows;
    const load=list?`for e in ctx.events {
        if e.kind=="search" {s.index=0;}
        if e.id=="prev" {s.index=max(0,s.index-1);}
        if e.id=="next" {s.index+=1;}
        ${sorts.map(n=>`if e.id=="${n.id}" {s.order=(s.order+1)%4;s.index=0;}`).join('\n        ')}
    }
    let q=library_query(s.index*${rows},${rows},ctx.search,["default","name","-difficulty","-score"][s.order]);
    s.index=q.offset/${rows};
    let c=();
    if q.total>0 {
        c=q.items[0];
        for item in q.items {if item.key==ctx.selected {c=item;}}
    }`:songs?`let c=library_get(ctx.selected);
    if c==() && ctx.library.count>0 {c=library_query(0,1,"","default").items[0];}`:'';
    return `fn draw${number}(ctx) {
    let s=ctx.state;
    if !s.contains("index") {s=#{index:0,order:0};}
    ${load}
    let k=min(ctx.width/1280.0,ctx.height/720.0);
    let fs=max(0.009,k*14.2);
    let ox=(ctx.width-1280.0*k)*0.5;
    let oy=(ctx.height-720.0*k)*0.5;
    ${background(page)}
    let nodes=[];
    ${nodes.map(render).join('\n    ')}
    #{replace_page:${number<2},refresh_hz:0,state:s,behind:behind,nodes:nodes}
}`;
  }
  function files(project) {
    validate(project);
    const {images,...design}=project;
    const perms=new Set(['ui.render','ui.interact','ui.override']);
    const body=[], cases=[];
    check(design.pages[0].active || design.pages[1].active,'请至少启用首页或选曲页');
    for(const [i,page] of design.pages.entries()) {
      if(!page.active) continue;
      const condition=i<2?`ctx.page=="${page.id}"`:`ctx.page=="panel" && ctx.route=="${page.id}"`;
      cases.push(`    if ${condition} {return draw${i}(ctx);}`);
      body.push(pageCode(page,i,perms));
    }
    const script=`// Phira Studio · Plugin API v7\n${body.join('\n\n')}\n\nfn on_ui(ctx,settings) {\n${cases.join('\n')}\n    #{refresh_hz:0}\n}\n`;
    const manifest={api:7,id:design.id,name:design.name,version:design.version,author:design.author,
      description:'使用 Phira Studio 制作的界面主题。',permissions:[...perms],assetFiles:{studio:'studio.json'}};
    const files={'main.rhai':script,'studio.json':quote(design)};
    if(Object.keys(images).length) {
      manifest.assetFiles.uiImages='images.json';
      files['images.json']=quote(images);
    }
    files['manifest.json']=JSON.stringify(manifest,null,2);
    return files;
  }
  return {files,zip:p=>Archive.pack(files(p))};
})();
