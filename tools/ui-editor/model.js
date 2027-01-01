// Design coordinates are 1280 × 720. Keep user data separate from generated Rhai.
const Studio = (() => {
  const types = {
    text: '文字', button: '按钮', rect: '矩形', circle: '圆形', image: '图片',
    progress: '进度条', cover: '曲绘', song: '曲目信息', list: '谱面列表'
  };
  const bindings = {
    name: '曲名', composer: '曲师', level: '等级', charter: '谱师',
    score: '最佳分数', count: '谱面总数', search: '搜索词', order: '当前排序'
  };
  const actions = {
    play: '直接游玩', library: '打开选曲页', detail: '谱面详情', native_library: '原生谱库',
    search: '搜索谱面', sort: '切换排序', home: '返回首页', back: '返回上页',
    settings: '设置', history: '游玩记录', favorites: '收藏', respack: '资源包',
    replays: '回放', plugins: '插件管理', profile: '个人资料', event: '活动', message: '消息'
  };
  const motions = {none:'无动画', fade:'淡入', rise:'上浮', slide:'滑入', zoom:'缩放', pulse:'呼吸循环'};
  const orders = ['默认排序','曲名排序','难度优先','高分优先'];
  const homeOnly = ['profile', 'event', 'message'];
  const samples = [
    ['Starfall','Mira Lane','IN 13',966530], ['Cloud Atlas','Aster','IN 15',994528],
    ['星海列车','木槿','HD 9',943201], ['Daybreak','April','IN 12',960013],
    ['Afterglow','Mira Lane','IN 14',983841], ['Solstice','Kaze','EZ 6',1000000],
    ['月下回廊','星野','IN 11',920122], ['Ice Lake','Sora','HD 10',976128]
  ].map(([name, composer, level, score], key) => ({name, composer, level, score, key, charter:'Studio'}));

  const clamp = (v, min, max) => Math.max(min, Math.min(max, v));
  const bytes = text => new TextEncoder().encode(text).length;
  const sizes = {
    text:[300,56], button:[224,70], rect:[330,160], circle:[114,114], image:[288,180],
    progress:[340,14], cover:[360,210], song:[390,65], list:[590,484]
  };
  function node(kind, id, changes={}) {
    const [w,h] = sizes[kind];
    return {
      kind, id, name:types[kind], x:Math.round((1280-w)/2), y:Math.round((720-h)/2), w, h, locked:false, hidden:false,
      color:({text:'#FFFFFF',song:'#FFFFFF',list:'#282840',progress:'#373550'})[kind] || '#8161FF',
      fg:'#FFFFFF', accent:'#8464FA', opacity:100, radius:kind==='progress'?7:15,
      size:kind==='song'?38:kind==='text'?34:24, align:'center', bold:true,
      text:kind==='button'?'选择谱面':kind==='text'?'双击编辑文字':'',
      binding:'name', action:'library', rows:5, value:68, image:'', fit:'cover',
      motion:'none', duration:0.4, delay:0, ...changes
    };
  }

  function page(id, name) {
    return {id, name, active:true, bg:'#141429', backdrop:'none', shade:70, nodes:[]};
  }
  function create(blank=false) {
    const home=page('home','首页'), library=page('library','选曲页');
    const project = {format:'phira-studio/1', id:'studio.'+Date.now().toString(36),
      name:blank?'未命名主题':'星落 · Starfall', version:'1.0.0', author:'', images:{}, pages:[home,library]};
    if (blank) return project;
    home.backdrop='cover';
    home.shade=80;
    home.bg='#100F2C';
    let seq=0;
    function add(p,kind,name,x,y,w,h,opts={}) {
      p.nodes.push(node(kind,'n'+(++seq),{name,x,y,w,h,...opts}));
    }
    function label(p,text,x,y,w,h,size,opts={}) {
      add(p,'text',text,x,y,w,h,{text,size,align:'left',...opts});
    }
    function song(p,binding,x,y,w,h,size,opts={}) {
      add(p,'song',bindings[binding],x,y,w,h,{binding,size,align:'left',...opts});
    }
    function button(p,text,action,x,y,w,h,opts={}) {
      add(p,'button',text,x,y,w,h,{text,action,size:22,radius:14,opacity:95,color:'#272540',...opts});
    }
    label(home,'PHIRA   /   PRO',74,50,310,48,28);
    for (const [i,a] of ['history','favorites','settings'].entries()) {
      button(home,actions[a],a,824+i*132,50,116,50,{size:19,radius:12,color:'#262541',opacity:80,bold:false});
    }
    add(home,'rect','强调线',78,278,44,8,{color:'#BBA9FF',radius:4});
    label(home,'N O W    P L A Y I N G',138,265,350,34,18,{color:'#E0D8FF'});
    song(home,'name',72,302,790,112,88,{motion:'rise',duration:0.52});
    song(home,'composer',78,422,358,43,29,{bold:false,color:'#F0EEFF'});
    song(home,'level',456,423,150,40,24,{color:'#CABFFF'});
    button(home,'选择谱面','library',360,540,200,78,{radius:18,color:'#373450',size:25});
    button(home,'开始游玩','play',78,540,256,78,{radius:18,color:'#7955F6',size:26,opacity:100,motion:'rise',delay:0.1});
    library.backdrop='cover';
    library.shade=96;
    label(library,'我的谱库',109,50,330,52,35);
    button(library,'搜索谱面','search',618,50,222,54);
    button(library,'切换排序','sort',856,50,160,54);
    button(library,'原生谱库','native_library',1032,50,168,54);
    add(library,'rect','曲目卡片',80,143,438,518,{color:'#191A32',radius:22,opacity:97});
    add(library,'cover','当前曲绘',80,143,438,260,{radius:22,motion:'fade'});
    song(library,'name',106,428,384,58,40);
    song(library,'composer',107,491,265,40,23,{bold:false,color:'#DDDDF3'});
    song(library,'level',375,491,110,40,23,{align:'right',color:'#C1ABFF'});
    button(library,'详情','detail',106,564,107,66,{color:'#34324C'});
    button(library,'开始游玩','play',228,564,262,66,{opacity:100,color:'#7955F6'});
    add(library,'list','本地谱面',550,143,650,518,{radius:14,size:23,motion:'rise'});
    return project;
  }

  function targets(p, here) {
    const entries=Object.entries(actions).filter(([key])=>here.id==='home'||!homeOnly.includes(key));
    for (const page of p.pages.slice(2)) {
      if (page.id!==here.id) entries.push([page.id,'子页 · '+page.name]);
    }
    return Object.fromEntries(entries);
  }
  function check(ok, message) { if (!ok) throw Error(message); }
  const color = s => typeof s==='string' && /^#[\da-f]{6}$/i.test(s);
  const validId = id => typeof id==='string' && /^[a-zA-Z0-9._-]{1,80}$/.test(id);
  const string = (s,n) => typeof s==='string' && s.length<=n && !/[\u0000-\u001f\u007f]/.test(s);
  const limits = {
    x:[0,1279], y:[0,719], w:[8,1280], h:[8,720], opacity:[0,100], radius:[0,360],
    size:[12,90], rows:[2,8], value:[0,100], duration:[0.1,10], delay:[0,10]
  };
  function minimum(n) {
    return n.kind==='list' ? [320, n.rows*48+66] : [8,8];
  }
  function constrain(n) {
    const [w,h]=minimum(n);
    n.w=clamp(Math.round(n.w),w,1280);
    n.h=clamp(Math.round(n.h),h,720);
    n.x=clamp(Math.round(n.x),0,1280-n.w);
    n.y=clamp(Math.round(n.y),0,720-n.h);
  }
  function validate(p) {
    check(p && p.format==='phira-studio/1','请打开本编辑器保存的工程或导出的插件 ZIP');
    check(validId(p.id),'插件 ID 只允许英文字母、数字、点、下划线和连字符，最多 80 字符');
    check(string(p.name,48) && p.name.trim() && bytes(p.name)<=160,'请填写有效的插件名称');
    check(string(p.version,24) && p.version.trim() && string(p.author,48),'请检查版本号和作者');
    check(Array.isArray(p.pages) && p.pages.length>=2 && p.pages.length<=10 &&
      p.pages[0].id==='home' && p.pages[1].id==='library','工程页面无效');
    check(p.images && typeof p.images==='object' && !Array.isArray(p.images) && Object.keys(p.images).length<=16,'最多可用 16 张自带图片');
    let pixels=0;
    for (const [id,b64] of Object.entries(p.images)) {
      check(/^img[a-z0-9]{1,24}$/.test(id) && typeof b64==='string' && b64.length<2800000 &&
        /^iVBORw0KGgo[A-Za-z0-9+/]*={0,2}$/.test(b64) && b64.length>=44 && b64.length%4===0,'图片资源无效');
      const header=new DataView(Uint8Array.from(atob(b64.slice(0,44)),c=>c.charCodeAt(0)).buffer);
      const w=header.getUint32(16),h=header.getUint32(20);
      check(w && h && w<=1024 && h<=1024,'图片最长边不能超过 1024 像素');
      pixels+=w*h;
    }
    check(pixels<=1048576,'图片合计超过 1048576 像素，请缩小或移除部分图片');
    const pageIds=new Set(), ids=new Set();
    for (const [i,b] of p.pages.entries()) {
      check((i<2 || /^page[a-z0-9]{1,20}$/.test(b.id)) && !pageIds.has(b.id) &&
        typeof b.id==='string' && string(b.name,32) && b.name.trim() && typeof b.active==='boolean','页面名称或 ID 无效');
      pageIds.add(b.id);
    }
    for (const b of p.pages) {
      check(color(b.bg) && Number.isInteger(b.shade) && b.shade>=0 && b.shade<=100 &&
        typeof b.backdrop==='string' && (['none','cover'].includes(b.backdrop)||Object.hasOwn(p.images,b.backdrop)),'背景数据无效');
      check(Array.isArray(b.nodes) && b.nodes.length<=50,'每页最多添加 50 个组件');
      check(b.nodes.filter(n=>n.kind==='list').length<=1,'每页只能放一个谱面列表');
      let chars=0, size=0;
      for (const n of b.nodes) {
        check(typeof n.id==='string' && /^n[a-z0-9]{1,24}$/.test(n.id) && !ids.has(n.id),'图层 ID 无效或重复');
        ids.add(n.id);
        check(string(n.name,48) && string(n.text,180) && [n.color,n.fg,n.accent].every(color) &&
          [n.hidden,n.bold,n.locked].every(v=>typeof v==='boolean'),'图层名称、文字或样式无效');
        for (const [dict,key] of [[types,n.kind],[bindings,n.binding],[motions,n.motion],[targets(p,b),n.action]]) {
          check(typeof key==='string' && Object.hasOwn(dict,key),'不支持的组件、动作或绑定');
        }
        check(['left','center','right'].includes(n.align) && ['contain','cover','stretch'].includes(n.fit) &&
          typeof n.image==='string' && (!n.image || Object.hasOwn(p.images,n.image)),'图层资源或布局无效');
        for (const [field,[lo,hi]] of Object.entries(limits)) {
          const v=n[field];
          check(Number.isFinite(v) && v>=lo && v<=hi && (['duration','delay'].includes(field)||Number.isInteger(v)),'属性超出范围 '+field);
        }
        const [w,h]=minimum(n);
        check(n.w>=w && n.h>=h && n.x+n.w<=1280 && n.y+n.h<=720,'请将图层放在画布内');
        if (n.hidden) continue;
        if (n.kind==='list') { chars+=50+256*n.rows; size+=1000+1480*n.rows; }
        if (n.kind==='song') {chars+=128; size+=530;}
        if (['button','text'].includes(n.kind)) {chars+=Math.max(n.text.length,65); size+=bytes(JSON.stringify(n.text))+72;}
        size+=230+(n.motion==='none'?0:160);
      }
      check(chars<=3970 && size<=30000,b.name+' 的内容过多，请减少文字或图层');
    }
    return p;
  }
  function query(p, s) {
    const rows=p.nodes.find(n=>!n.hidden && n.kind==='list')?.rows;
    const items=(s.empty?[]:samples).filter(c=>!rows ||
      [c.name,c.composer,c.charter,c.level].some(t=>t.toLowerCase().includes(s.search.trim().toLowerCase())));
    const cmp=[null,(a,b)=>a.name<b.name?-1:a.name>b.name?1:0,
      (a,b)=>+b.level.split(' ')[1]-a.level.split(' ')[1],(a,b)=>b.score-a.score][s.order];
    if (rows && cmp) items.sort(cmp);
    const count=rows?Math.max(1,Math.ceil(items.length/rows)):1;
    const index=rows?Math.min(s.index,count-1):0;
    const visible=rows?items.slice(index*rows,index*rows+rows):items;
    const chart=visible.find(c=>c.key===s.selected)||visible[0];
    return {chart, visible, count, index, total:s.empty?0:samples.length};
  }
  return {create, node, page, types, bindings, actions, motions, orders, samples, clamp, limits,
    minimum, constrain, validate, targets, query, check};
})();
