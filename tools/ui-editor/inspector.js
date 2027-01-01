const escapeHtml = s=>String(s).replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
function inspector(project, page, selected) {
  const n=selected||page;
  const section=(title,body)=>`<section><h2>${title}</h2>${body}</section>`;
  const field=(text,key)=> {
    const [min,max]=Studio.limits[key];
    return `<label class="field"><span>${text}</span><input type="number" aria-label="${text}" data-prop="${key}" min="${min}" max="${max}" step="${['delay','duration'].includes(key)?0.1:1}" value="${n[key]}"></label>`;
  };
  const text=(label,key,max)=>`<input type="text" aria-label="${label}" data-prop="${key}" maxlength="${max}" value="${escapeHtml(n[key])}">`;
  const row=(label,body)=>`<label class="property"><span>${label}</span>${body}</label>`;
  const pair=(a,b)=>`<div class="row">${a}${b}</div>`;
  const choose=(label,key,dict)=>row(label,`<select data-prop="${key}" aria-label="${label}">${Object.entries(dict).map(([v,name])=>
    `<option value="${v}" ${v===n[key]?'selected':''}>${escapeHtml(name)}</option>`).join('')}</select>`);
  const color=(label,key)=>`<div class="property"><span>${label}</span>
    <div class="fieldColor"><input aria-label="${label}" type="color" data-prop="${key}" value="${n[key]}">
    <input aria-label="${label} HEX" data-prop="${key}" type="text" maxlength="7" value="${n[key]}" spellcheck="false"></div></div>`;
  const range=(label,key)=>row(label,`<input type="range" data-prop="${key}" min="0" max="100" value="${n[key]}"><output>${n[key]}%</output>`);
  const button=(cmd,label,cls='border')=>`<button class="${cls}" data-cmd="${cmd}">${label}</button>`;
  if(!selected) return section('页面',`
    ${page.id.startsWith('page')?
      `<div class="field">${text('子页名称','name',32)}</div>`:
      `<label class="row"><input type="checkbox" data-prop="active" ${n.active?'checked':''}>接管${page.name}</label>
       <p>关闭后导出将保留原生${page.name}。设计稿仍会保留。</p>`}
    <p>设计尺寸为 1280 × 720。内容等比居中，背景铺满屏幕。</p>`)+
    section('页面背景',color('底色','bg')+choose('背景图','backdrop',{
      none:'纯色',cover:'当前谱面曲绘',...(!['none','cover'].includes(n.backdrop)?{[n.backdrop]:'自带图片'}:{})
    })+(n.backdrop!=='none'?range('渐变遮罩','shade'):'')+
    button('background',icon('image')+' 上传背景图')+
    button('sample',icon('cover')+' 固定使用星落插画'))+
    section('页面操作',button('addPage',icon('plus')+' 添加子页面')+
      (n.id.startsWith('page')?button('removePage','删除此子页','border danger'):'')+
      button('clear','清空本页图层','border danger'));
  const title=`<div class="field wide">${icon(n.kind)}${text('图层名称','name',48)}</div>`;
  const label=['text','song','button'].includes(n.kind);
  const content=[];
  if(n.locked) return section('图层已锁定',button('lock',icon('unlock')+' 解锁 '+escapeHtml(n.name)));
  if(n.hidden) return section('图层已隐藏',button('unhide',icon('eye')+' 显示 '+escapeHtml(n.name)));
  if(['text','button'].includes(n.kind)) content.push(row('显示文字',`<div class="field">${text('显示文字','text',180)}</div>`));
  if(n.kind==='button') content.push(choose('点击动作','action',Studio.targets(project,page)));
  if(n.kind==='song') content.push(choose('绑定数据','binding',Studio.bindings));
  if(n.kind==='list') content.push(pair(field('行数','rows'),field('字号','size')), '<p>点击行即可选曲。可添加搜索和排序按钮。</p>');
  if(['cover','image'].includes(n.kind)) {
    content.push(choose('填充','fit',{cover:'居中裁剪',contain:'完整显示',stretch:'拉伸'}));
    if(n.kind==='image') content.push(button('replace',icon('image')+' 更换图片'));
    else content.push('<p>游戏内显示玩家所选谱面的曲绘。</p>');
  }
  if(n.kind==='progress') content.push(range('进度','value'));
  const align=`<div class="align">${['左对齐','水平居中','右对齐','顶对齐','垂直居中','底对齐'].map((tip,i)=>
    `<button title="${tip}" data-align="${i}">${icon(['left','middle','end','top','vertical','bottom'][i])}</button>`).join('')}</div>`;
  const geometry=align+pair(field('X','x'),field('Y','y'))+pair(field('W','w'),field('H','h'));
  const appearance=[];
  if(!['cover','image'].includes(n.kind)) appearance.push(color(['text','song'].includes(n.kind)?'文字颜色':'填充颜色','color'));
  if(['button','list','progress'].includes(n.kind)) appearance.push(color(n.kind==='progress'?'进度颜色':'文字颜色','fg'));
  if(n.kind==='list') appearance.push(color('选中色','accent'));
  if(label) appearance.push(`<div class="inline">${field('字号','size')}<button data-cmd="bold" title="加粗" class="${n.bold?'on':''}"><b>B</b></button>
    ${['left','center','right'].map(v=>`<button data-text-align="${v}" title="${{left:'左对齐',center:'居中',right:'右对齐'}[v]}" class="${n.align===v?'on':''}">${icon(v+'Text')}</button>`).join('')}</div>`);
  if(!['text','song','circle'].includes(n.kind)) appearance.push(field('圆角半径','radius'));
  appearance.push(range('不透明度','opacity'));
  const motion=choose('效果','motion',Studio.motions)+(n.motion!=='none'?
    pair(field('时长','duration'),field('延迟','delay'))+'<p>单位为秒，在预览模式中播放。</p>':'');
  return section(icon(n.kind)+Studio.types[n.kind],title+content.join(''))+
    section('位置与尺寸',geometry)+section('外观',appearance.join(''))+section('动画',motion);
}
