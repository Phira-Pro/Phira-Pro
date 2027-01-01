const Preview = (() => {
  const $=id=>document.getElementById(id);
  const el=(parent,cls,css={})=>{
    const e=document.createElement('div');
    e.className=cls;
    Object.assign(e.style,css);
    parent.append(e);
    return e;
  };
  const px=n=>n+'px';
  const src=(p,key)=>'data:image/png;base64,'+p.images[key];
  const box=(x,y,w,h)=>({left:px(x),top:px(y),width:px(w),height:px(h)});
  function image(e,url,fit) {
    const img=document.createElement('img');
    img.src=url;
    img.alt='';
    img.style.objectFit=fit==='stretch'?'fill':fit;
    img.draggable=false;
    e.append(img);
    return img;
  }
  function caption(n,q,s) {
    const c=q.chart;
    if(n.kind==='song') {
      if(n.binding==='count') return q.total;
      if(n.binding==='order') return Studio.orders[s.order];
      if(n.binding==='search') return s.search;
      return c?.[n.binding]??(n.binding==='name'?'暂无谱面':'');
    }
    if(n.kind==='button') {
      if(!c && ['play','detail'].includes(n.action)) return '原生谱库';
      if(n.action==='sort' && s.order) return Studio.orders[s.order];
      if(n.action==='search' && s.search) return s.search;
    }
    return n.text;
  }

  function list(e,n,q) {
    const h=(n.h-60)/n.rows-8, th=Math.min(64,h-10), tw=Math.round(th*1.38);
    const size=Math.min(n.size,Math.round(h*.44));
    const colors={color:n.fg,background:n.color,borderRadius:px(n.radius)};
    if(!q.visible.length) {
      const empty=el(e,'part',{...box(0,0,n.w,n.h-50),fontSize:'22px',color:n.fg});
      empty.textContent='没有匹配的谱面';
    }
    for(const [i,c] of q.visible.entries()) {
      const row=el(e,'part',{...box(0,i*(h+8),n.w,h),...colors,fontSize:px(size)});
      if(c===q.chart) row.style.background=n.accent;
      row.dataset.act='select';
      row.dataset.key=c.key;
      Object.assign(image(row,sampleCover(c.key),'cover').style,{width:px(tw),height:px(th),borderRadius:px(Math.min(n.radius,10))});
      const title=document.createElement('b'),level=document.createElement('em');
      title.textContent=c.name;
      level.textContent=c.level;
      level.style.fontSize=px(Math.min(20,size));
      row.append(title,level);
    }
    for(const [x,label,cmd,enabled] of [[0,'上一页','prev',q.index>0],[n.w-106,'下一页','next',q.index+1<q.count]]) {
      const btn=el(e,'part',{...box(x,n.h-50,106,50),...colors,fontSize:'19px',borderRadius:'12px'});
      btn.textContent=label;
      if(enabled) btn.dataset.act=cmd;
      else btn.style.opacity=.45;
    }
    el(e,'part',{...box(106,n.h-50,n.w-212,50),fontSize:'19px',color:n.fg}).textContent=`${q.index+1}  /  ${q.count}`;
  }
  function layer(n,p,q,s,anim) {
    const e=el($('stage'),'item',{...box(n.x,n.y,n.w,n.h),opacity:n.opacity/100});
    e.dataset.id=n.id;
    const r=Math.min(n.w/2,n.h/2,n.radius);
    if(!['text','song','list'].includes(n.kind)) e.style.borderRadius=px(r);
    if(['button','rect','progress'].includes(n.kind)) e.style.background=n.color;
    if(['text','song','button'].includes(n.kind)) {
      const label=document.createElement('span');
      label.textContent=caption(n,q,s);
      e.append(label);
      Object.assign(e.style,{fontWeight:n.bold?'700':'400',fontSize:px(n.size),
        justifyContent:{left:'flex-start',center:'center',right:'flex-end'}[n.align],
        color:n.kind==='button'?n.fg:n.color});
      if(n.kind==='button') {
        e.dataset.act=!q.chart&&['play','detail'].includes(n.action)?'native_library':n.action;
      }
    } else if(n.kind==='list') list(e,n,q);
    else if(n.kind==='circle') {
      const d=Math.min(n.w,n.h);
      el(e,'',{width:px(d),height:px(d),background:n.color,borderRadius:'100%'});
    } else if(n.kind==='progress') {
      el(e,'part',{...box(0,0,n.w*n.value/100,n.h),background:n.fg,borderRadius:px(r)});
    } else if(n.kind==='cover' && q.chart) image(e,sampleCover(q.chart.key),n.fit);
    else if(n.kind==='image' && n.image) image(e,src(p,n.image),n.fit);
    if(anim && n.motion!=='none' && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
      const pulse=n.motion==='pulse';
      const from={fade:'none',rise:'translateY(24px)',slide:'translateX(-32px)',zoom:'scale(.8)',pulse:'scale(.94)'};
      e.animate([{opacity:pulse?.72*n.opacity/100:0,transform:from[n.motion]},
        {opacity:n.opacity/100,transform:'none'}],{duration:n.duration*1000,delay:n.delay*1000,iterations:pulse?Infinity:1,
        direction:pulse?'alternate':'normal',fill:'backwards',easing:pulse?'ease-in-out':'cubic-bezier(.33,1,.67,1)'});
    }
    return e;
  }
  function draw(p,page,s,anim) {
    const q=Studio.query(page,s);
    const base=page.backdrop==='cover'?q.chart&&sampleCover(q.chart.key):
      page.backdrop==='none'?null:src(p,page.backdrop);
    const tint=a=>page.bg+Math.round(a*2.55).toString(16).padStart(2,'0');
    const wall=$('wall');
    wall.style.backgroundColor=page.bg;
    wall.style.backgroundImage=base?`linear-gradient(90deg,${tint(page.shade)},${tint(page.shade*.19)}),url("${base}")`:'none';
    $('stage').replaceChildren();
    for(const n of page.nodes) if(!n.hidden && (!anim||n.opacity>0)) layer(n,p,q,s,anim);
    $('host').innerHTML=page.id==='home'?
      `<button data-native="plugins" title="插件管理">${icon('gear')}</button>`:
      `<button data-native="back" title="返回">${icon('back')}</button>`;
    return q;
  }
  return {draw,box,layer};
})();
