// All artwork comes from the user's own local library. No paths leave the client.
fn label(text, x, y, w, h, size, color, bold) {
    #{kind:"text", rect:[x,y,w,h], text:text, align:[0.0,0.5], color:color, size:size, bold:bold}
}
fn btn(id, text, x, y, w, h, primary) {
    #{kind:"button", id:id, text:text, rect:[x,y,w,h], radius:0.018, size:0.41, bold:primary,
      color:if primary {"#BAF877"} else {"#242937"}, fg:if primary {"#151D13"} else {"#EDF0F8"}}
}
fn link(id, target, text, x, y, w, h, primary) {
    let b = btn(id,text,x,y,w,h,primary);
    b.open = target;
    b
}
fn action(target, key, text, x, y, w, h, primary) {
    let b = link(target,target,text,x,y,w,h,primary);
    b.chart = key;
    b
}
fn dim(x,y,w,h) {
    #{kind:"rect",rect:[x,y,w,h],color:"#161922",radius:0.028}
}
fn screen(ctx, s, nodes, key) {
    #{replace_page:ctx.page != "panel", state:s, refresh_hz:0,
      behind:[#{kind:"rect", rect:[0,0,ctx.width,ctx.height],color:"#141724",end_color:"#090B11",vertical:true}],
      nodes:[#{kind:"group",rect:[0,0,1.76,0.728],anchor:[0.5,0.5],children:nodes,
          animate:#{key:key, duration:0.36, from:[0,0.05,0.985,0], easing:"out_cubic"}}]}
}
fn header(title) {
    [
      #{kind:"line", rect:[0.064,0.064,0.028,-0.054], stroke:0.011, color:"#BAF877"},
      #{kind:"line", rect:[0.089,0.064,0.028,-0.054], stroke:0.011, color:"#879BFE"},
      label(title,0.144,0,0.46,0.079,0.65,"#FAFBFF",true)
    ]
}
fn empty(ctx, s, nodes, text) {
    nodes.push(dim(0,0.115,1.76,0.61));
    nodes.push(label(text,0.085,0.255,1.6,0.105,0.85,"#F7F9FF",true));
    nodes.push(label("前往原生谱库导入或下载谱面，返回这里即可刷新。",0.085,0.375,1.6,0.08,0.45,"#AFB6C9",false));
    nodes.push(link("native","native_library","打开原生谱库",0.085,0.513,0.42,0.107,true));
    screen(ctx,s,nodes,"empty")
}
fn home(ctx,s) {
    let nodes = header("PHIRA PRO");
    nodes.push(link("profile","profile","个人资料",0.805,0,0.24,0.079,false));
    nodes.push(link("history","history","历史",1.07,0,0.2,0.079,false));
    nodes.push(link("settings","settings","设置",1.295,0,0.2,0.079,false));
    let tools = link("tools","page","快捷入口",1.52,0,0.24,0.079,false);
    tools.route = "shortcuts";
    nodes.push(tools);
    if ctx.library.count == 0 {return empty(ctx,s,nodes,"从第一份谱面开始");}
    let c = library_get(ctx.selected);
    if c == () {c = library_query(0,1,"","default").items[0];}
    nodes.push(#{kind:"image",rect:[0,0.122,1.76,0.606], image:c.cover, fit:"cover",radius:0.036});
    nodes.push(#{kind:"rect",rect:[0,0.122,1.76,0.606],color:"#111322FA",end_color:"#12132635",radius:0.036});
    nodes.push(label("PRISM    /    LOCAL MIX",0.076,0.18,0.89,0.06,0.39,"#BAF877",true));
    nodes.push(label(c.name,0.07,0.265,1.32,0.125,1.05,"#FFFFFF",true));
    nodes.push(label(c.composer + "    /    " + c.level,0.076,0.393,1.28,0.07,0.46,"#DADEEE",false));
    nodes.push(link("library","library","选择谱面    " + ctx.library.count,0.076,0.534,0.45,0.117,true));
    nodes.push(action("play",c.key,"直接游玩",0.55,0.534,0.33,0.117,false));
    // The renderer animates these bars between script updates.
    for i in 0..11 {
        let h = [0.06,0.12,0.18,0.1,0.2,0.24,0.14,0.08,0.13,0.09,0.05][i];
        nodes.push(#{kind:"rect",rect:[1.24 + i*0.036,0.424 - h*0.5,0.014,h],radius:0.007,color:"#EEFFE1D0",
            animate:#{key:"bar",duration:0.43 + (i%5)*0.125,delay:0.06*i,from:[0,0,0.44,0.5],
                       repeat:"ping_pong",easing:"in_out_sine"}});
    }
    screen(ctx,s,nodes,"hero")
}
fn shortcuts(ctx,s) {
    let nodes=header("快捷入口");
    let keys=["library","native_library","favorites","respack","replays","plugins"];
    let names=["棱镜选曲","原生谱库","收藏","资源包","回放","插件管理"];
    for i in 0..6 {
        nodes.push(link(keys[i],keys[i],names[i],0.06+(i%3)*0.56,0.15+(i/3)*0.22,0.52,0.19,i==0));
    }
    nodes.push(link("home","home","返回首页",0.06,0.613,0.34,0.10,false));
    screen(ctx,s,nodes,"tools")
}
fn library(ctx,s) {
    for e in ctx.events {
        if e.kind == "search" {s.start=0;}
        if e.id == "prev" {s.start=max(0,s.start-5);}
        if e.id == "next" {s.start+=5;}
        if e.id == "order" {s.order=(s.order+1)%4; s.start=0;}
    }
    let q = library_query(s.start,5,ctx.search,["default","name","-difficulty","-score"][s.order]);
    s.start = q.offset;
    let nodes = header("本地谱库");
    let search = if ctx.search == "" {"搜索曲名 / 曲师"} else {ctx.search};
    nodes.push(link("search","search",search,0.706,0,0.45,0.079,false));
    nodes.push(btn("order",["默认排序","按曲名","难度优先","高分优先"][s.order],1.178,0,0.28,0.079,false));
    nodes.push(link("original","native_library","原生谱库",1.48,0,0.28,0.079,false));
    if q.total == 0 {return empty(ctx,s,nodes,"没有匹配的谱面");}
    let c = q.items[0];
    for item in q.items { if item.key == ctx.selected {c=item;} }
    let card=[
        dim(0,0,0.71,0.615),
        #{kind:"image",rect:[0,0,0.71,0.318],image:c.cover,fit:"cover",radius:0.026},
        label(c.name,0.033,0.333,0.645,0.079,0.64,"#F9FAFF",true),
        label(c.composer,0.035,0.409,0.425,0.054,0.39,"#ACB5CC",false),
        label(c.level,0.484,0.409,0.20,0.054,0.4,"#BAF877",true),
        action("detail",c.key,"详情",0.033,0.49,0.18,0.095,false),
        action("play",c.key,"开始游玩",0.234,0.49,0.443,0.095,true)
    ];
    nodes.push(#{kind:"group", rect:[0,0.113,0.71,0.615], children:card,
        animate:#{key:c.key,duration:0.22,from:[-0.025,0,1,0.6]}});
    for (item,i) in q.items {
        let y=0.113+i*0.105;
        let active=item.key==c.key;
        let bg=if active {"#293728"} else {"#1D212D"};
        nodes.push(#{kind:"button",id:"row"+i,open:"select",chart:item.key,rect:[0.746,y,1.014,0.094],
            color:bg,border:if active {"#BAF877"} else {"#FFFFFF08"},stroke:0.002,radius:0.016});
        nodes.push(#{kind:"image",rect:[0.759,y+0.01,0.119,0.074],image:item.cover,fit:"cover",radius:0.009});
        nodes.push(label(item.name,0.907,y+0.005,0.59,0.049,0.41,"#F6F7FF",true));
        nodes.push(label(item.composer,0.908,y+0.052,0.59,0.035,0.3,"#A9B3C8",false));
        nodes.push(label(item.level,1.532,y+0.01,0.208,0.074,0.39,if active {"#BAF877"} else {"#B4C0F5"},true));
    }
    let prev=btn("prev","上一页",0.746,0.65,0.226,0.078,false);
    prev.disabled=s.start==0;
    nodes.push(prev);
    let next=btn("next","下一页",1.534,0.65,0.226,0.078,false);
    next.disabled=s.start+5>=q.total;
    nodes.push(next);
    nodes.push(#{kind:"text",text:""+(s.start/5+1)+"  /  "+((q.total+4)/5)+"     ·     "+q.total+" 首",
        rect:[0.985,0.65,0.535,0.078],size:0.36,color:"#B3BED3"});
    screen(ctx,s,nodes,"list")
}
fn on_ui(ctx, settings) {
    let s=ctx.state;
    if !s.contains("start") {s=#{start:0, order:0};}
    if ctx.page=="home" {return home(ctx,s);}
    if ctx.page=="library" {return library(ctx,s);}
    if ctx.page=="panel" && ctx.route=="shortcuts" {return shortcuts(ctx,s);}
    #{refresh_hz:0}
}
