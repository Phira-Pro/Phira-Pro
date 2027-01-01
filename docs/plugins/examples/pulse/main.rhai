// PRO — Phira Pro. All distances are relative to half the viewport width.
// Host-side animation and a single library query per page keep idle frames script-free.
fn tr(english,zh,en) {if english {en} else {zh}}
fn box(x,y,w,h,color,r) {
    #{kind:"rect",rect:[x,y,w,h],color:color,radius:r}
}
// A badge is one native node, including its centred label.
fn badge(text,x,y,w,h,r,size,bg,fg) {
    let b=box(x,y,w,h,bg,r);
    b.text=text;b.size=size;b.fg=fg;b.bold=true;
    b
}
fn picture(source,x,y,w,h,r) {
    #{kind:"image",image:source,rect:[x,y,w,h],fit:"cover",radius:r}
}
fn glyph(source,x,y,d,color) {
    #{kind:"image",image:source,rect:[x,y,d,d],fit:"contain",color:color}
}
// atlas cells are 40 × 40 with a transparent inset. Old v7 clients keep the single-image glyphs.
fn symbol(o,idx,fallback,x,y,d,color) {
    if !o.atlas {return glyph(fallback,x,y,d,color);}
    #{kind:"image",image:"symbols",rect:[x,y,d,d],fit:"stretch",color:color,
        region:[(idx%8)/8.0,(idx/8)/6.0,0.125,1.0/6.0]}
}
fn motif(x,y,w,h,color) {
    #{kind:"image",image:"symbols",rect:[x,y,w,h],fit:"stretch",color:color,region:[0.25,5.0/6.0,0.75,1.0/6.0]}
}
fn label(text,x,y,w,h,size,color,align,bold) {
    // Bound long chart credits before serialisation. The native text renderer fits the actual width.
    if text.len>36 {text=text.sub_string(0,35)+"…";}
    let n=#{kind:"text",text:text,rect:[x,y,w,h],size:size};
    if align!=0.5 {n.align=[align,0.5];}
    if bold {n.bold=true;}
    if color!="#FFFFFF" {n.color=color;}
    n
}
fn button(o,id,dest,x,y,w,h,r,color) {
    let b=#{kind:"button",id:id,rect:[x,y,w,h],radius:r,color:color};
    if dest!="" {b.open=dest;}
    if o.enhanced {b.hover="#FFFFFF19";}
    b
}
fn enter(o,n,key,dx,dy,wait) {
    if o.motion {
        n.animate=#{key:key,duration:0.29,delay:wait,from:[dx,dy,1,0],easing:"out_cubic"};
    }
    n
}
fn group(x,y,w,h,contents) {
    #{kind:"group",rect:[x,y,w,h],children:contents}
}
fn panel(x,y,w,h,color) {
    #{kind:"image",image:"cut",fit:"stretch",rect:[x,y,w,h],color:color}
}
fn action(o,id,dest,text,x,y,w,h,size) {
    let b=button(o,id,dest,x,y,w,h,0.009,"#00000000");
    b.text=text;b.size=size;b.bold=true;
    b
}
fn disk(o,x,y,d,home) {
    let halo=d*1.255;
    let rim=picture("rim",(d-halo)*0.5,(d-halo)*0.5,halo,halo,0);
    let core=picture("disc",0,0,d,d,0);
    let lines=picture("drift",0,0,d,d,0);
    lines.color="#87155326";
    if o.motion {
        rim.animate=#{key:"aura",duration:0.69,repeat:"ping_pong",easing:"in_out_sine",from:[0,0,0.927,0.12],to:[0,0,1.013,0.75]};
        if o.beat {rim.animate.beat=true;}
        lines.animate=#{key:"geometry",duration:4.9,repeat:"ping_pong",easing:"in_out_sine",
            from:[-0.009*d,0.036*d,0.964,0.72],to:[0.009*d,-0.036*d,1.003,1]};
    }
    let parts=[];
    if o.motion || !home {parts.push(rim);}
    parts.push(core);
    parts.push(lines);
    if home {
        parts.push(picture("wordmark",d*0.139,d*0.361,d*0.722,d*0.311,0));
    } else {
        parts.push(picture("wordmark",d*0.209,d*0.234,d*0.582,d*0.251,0));
        parts.push(label(tr(o.en,"开始","Play"),0,d*0.478,d,d*0.164,0.327,"#FFFFFF",0.5,true));
    }
    let face=group(x-d*0.5,y-d*0.5,d,d,parts);
    if o.motion {
        face.animate=#{key:"pulse",duration:0.69,repeat:"ping_pong",easing:"in_out_sine",from:[0,0,0.982,1],to:[0,0,1.018,1]};
        if o.beat {face.animate.beat=true;}
    }
    face
}
fn circle_action(o,id,dest,x,y,d) {
    let b=button(o,id,dest,x-d*0.5,y-d*0.5,d,d,d*0.5,"#00000000");
    if o.enhanced {b.hit_circle=true;}
    b
}
fn play_button(o,s,c,b) {
    b.chart=c.key;
    if o.mods && s.mod_chart==c.key {b.mods=s.mod_list;}
    b
}
fn frame(o,s,c,nodes,library) {
    let h=o.h;
    let bg=[box(0,0,2,h,"#161828",0)];
    let art=library && c!=() && o.art;
    let source=if !art {"dusk"} else if c.contains("backdrop") {c.backdrop} else {c.cover};
    let scene=picture(source,0,0,2,h,0);
    if o.motion {
        scene.animate=#{key:"landscape",duration:13.0,repeat:"ping_pong",easing:"in_out_sine",
            from:[-0.014,0.007*h,1.026,1],to:[0.021,-0.012*h,1.075,1]};
    }
    bg.push(scene);
    // Fade the old thumbnail over the new backdrop. Only one high-resolution cover stays resident.
    if art && o.motion && o.previous!=() && o.previous.key!=c.key {
        let overlay=picture(o.previous.cover,0,0,2,h,0);
        overlay.animate=#{key:"fade"+c.key,duration:0.29,from:[0,0,1.025,1],to:[0,0,1.045,0],easing:"out_quad"};
        bg.push(overlay);
    }
    if !library && o.motion && s.mode!="browse" {
        let snow=#{kind:"image",image:"snow",rect:[0,-h,2,2*h],fit:"stretch",color:"#FAFCFFB0",
            animate:#{key:"snowfall",duration:15.0,repeat:"loop",easing:"linear",from:[0,0,1,1],to:[0,h,1,1]}};
        bg.push(snow);
    }
    let shadow=box(0,0,2,h,if library {"#070C182D"} else {"#0D101922"},0);
    shadow.end_color=if library {"#050A1416"} else {"#11152538"};
    shadow.vertical=true;
    if library || !s.folded {bg.push(shadow);}
    #{replace_page:true,refresh_hz:0,behind:bg,nodes:nodes,state:s}
}
// The top bar and tile ribbon share the same edge inset on wide phones.
fn toolbar(o,library,mode) {
    let h=o.top;
    let cy=h*0.5;
    let icon=0.039*o.font;
    let x=if library {max(0.155,o.edge+0.056)} else {o.edge};
    let n=[box(0,0,2,h,"#18191AFC",0)];
    if !library {
        let bg=if mode=="settings" {"#C91D51"} else {"#00000000"};
        n.push(button(o,"top_settings","",x-0.023,0,0.099,h,0.012,bg));
        n.push(symbol(o,0,"icon:settings",x+0.007,cy-0.02,0.04,"#FFFFFF"));
        x+=0.123;
    }
    n.push(symbol(o,1,"wave",x,cy-icon*0.59,icon*1.18,"#00F2B8"));
    n.push(label("PRO",x+0.055,0,0.1,h,0.413*o.font,"#FFFFFF",0.0,true));
    n.push(button(o,"home",if library {"home"} else {""},x-0.015,0,0.19,h,0,"#00000000"));
    n.push(box(x+0.003,h-0.006,0.037,0.004,"#FFFFFF",0.002));
    if library {
        n.push(label(tr(o.en,"选曲","Play"),x+0.206,0,0.156,h,0.418*o.font,"#E8FFFC",0.0,true));
    } else {
        let tools=["event","respack","browse_top","message"];
        let icons=["icon:star","icon:respack","stack","icon:msg"];
        for (key,i) in tools {
            let tx=x+0.211+i*0.097;
            let active=key=="browse_top" && mode=="browse";
            n.push(button(o,key,if key=="browse_top" {""} else {key},tx,0,0.101,h,0.009,if active {"#F44F84"} else {"#00000000"}));
            n.push(symbol(o,2+i,icons[i],tx+0.031,cy-0.019,0.038,"#F5F5F6"));
        }
    }
    for (name,i) in [tr(o.en,"收藏","Favorites"),tr(o.en,"记录","History"),tr(o.en,"回放","Replays")] {
        let tx=if o.clock {if library {0.765+0.204*i} else {0.828+0.195*i}} else if library {0.898+0.21*i} else {0.973+0.198*i};
        let id=["favorites","history","replays"][i];
        n.push(button(o,id,id,tx,0,0.178,h,0.008,"#00000000"));
        n.push(symbol(o,6+i,["icon:star","clock","replay"][i],tx+0.01,cy-icon*0.5,icon,"#E0E5EA"));
        n.push(label(name,tx+0.057,0,0.137,h,0.37*o.font,"#E2E5EC",0.0,false));
    }
    let px=1.65-o.edge*0.366;
    if o.clock {n.push(#{kind:"clock",rect:[px-0.194,0,0.155,h],size:0.346*o.font,color:"#FFD1E6"});}
    n.push(box(px-0.026,cy-0.019,0.002,0.038,"#FFFFFF45",0));
    n.push(button(o,if library {"native"} else {"profile"},if library {"native_library"} else {"profile"},px,0,2-o.edge-px,h,0.008,"#00000000"));
    n.push(symbol(o,if library {9} else {10},if library {"folder"} else {"icon:user"},px+0.009,cy-icon*0.53,icon*1.06,"#F2F5FF"));
    n.push(label(if library {tr(o.en,"谱面库","Library")} else {tr(o.en,"个人资料","Profile")},px+0.074,0,0.201,h,0.375*o.font,"#FFFFFF",0.0,true));
    n
}
fn ribbon(o,s,c) {
    let sc=o.scale/0.86;
    let small=0.332*sc;
    let large=min(0.686*sc,o.h*0.688);
    let d=if s.folded {large} else {small};
    let y=o.h*0.5;
    let x=1.0-0.323*sc;
    let cx=if s.folded {1.0} else {x};
    let cy=if s.folded {y} else {y+0.024};
    let n=[];
    if !s.folded {
        let t=max(if o.compact {0.17} else {0.148},0.147*sc);
        let width=0.207*sc;
        let marks=["icon:settings","icon:play","icon:play","stack","icon:close"];
        let names=[tr(o.en,"设置","Settings"),tr(o.en,"开始游戏","Play"),tr(o.en,"快速游玩","Quick play"),tr(o.en,"浏览谱面","Browse"),tr(o.en,"收起","Close")];
        let keys=["settings","library","quick","browse","fold"];
        let targets=["","library","play","",""];
        let colors=["#555558","#6644CB","#ECA600","#9CC800","#EB3293"];
        if c==() {names[2]=tr(o.en,"导入谱面","Import");keys[2]="import";targets[2]="native_library";marks[2]="icon:download";}
        // Extend both neighbouring tiles behind the entire disc including the
        // narrow corners exposed at the low point of its pulse on wide phones.
        let band=[box(0,0,2.0,t,"#303033F7",0),
            box(x-small*0.56,0,small*0.57,t,colors[0],0),
            box(x,0,small*0.56,t,colors[1],0)];
        for i in 0..5 {
            let tx=x+if i==0 {-small*0.428-width} else {small*0.428+(i-1)*width};
            let mid=tx+width*0.5;
            let size=t*if o.atlas {0.37} else {[0.46,0.28,0.291,0.324,0.28][i]};
            band.push(#{kind:"image",image:"tile",fit:"stretch",rect:[tx-width*0.087,0,width*1.176,t],color:colors[i]});
            if s.mode=="" {
                let b=button(o,keys[i],targets[i],tx,0,width,t,0,"#00000000");
                if i==2 && c!=() {b=play_button(o,s,c,b);}
                band.push(b);
            }
            if !o.atlas && (i==1 || i==2 || i==4) {
                let ring=box(mid-t*0.158,t*0.25,t*0.316,t*0.316,"#00000000",t*0.158);
                ring.border="#FFFFFF";ring.stroke=0.0035;band.push(ring);
            }
            let mark=if i==2 && c==() {glyph(marks[i],mid-size*0.5,t*0.408-size*0.5,size,"#FFFFFF")}
                else {symbol(o,[0,11,12,4,13][i],marks[i],mid-size*0.5,t*0.408-size*0.5,size,"#FFFFFF")};
            band.push(mark);
            band.push(label(names[i],tx,t*0.637,width,t*0.324,if o.compact {0.4} else {0.352*o.font},"#FFFFFF",0.5,true));
        }
        n.push(enter(o,group(0,cy-t*0.5,2,t,band),"ribbon",0,0.017,0));
    }
    let layers=[disk(o,d*0.5,d*0.5,d,true)];
    if s.mode=="" {layers.push(circle_action(o,"hub","",d*0.5,d*0.5,d));}
    let hub=group(cx-d*0.5,cy-d*0.5,d,d,layers);
    if o.motion {
        hub.animate=#{key:if s.folded {"center"} else {"expanded"},duration:0.32,
            from:if s.folded {[x-1.0,0.024,small/large,1]} else {[1.0-x,-0.024,large/small,1]},easing:"out_cubic"};
    }
    n.push(hub);
    n
}
fn scrim(o,id,x,w,color) {
    let b=button(o,id,"",x,o.top,w,o.h-o.top,0,color);
    if o.enhanced {b.hover="#00000000";}
    b
}
fn drawer(o,s) {
    let t=max(o.touch,0.088);
    let w=if o.compact {1.04} else {0.863};
    let rail=o.edge+0.216;
    let x=rail+0.027;
    let span=w-x-0.027;
    let left=o.edge-0.019;
    let y=o.top+0.018;
    let p=[box(0,o.top,rail,o.h-o.top,"#24222B",0),box(rail,o.top,w-rail,o.h-o.top,"#302D38",0),
        label(tr(o.en,"设置","Settings"),x,y,span-0.125,t,0.63*o.font,"#FFFFFF",0.0,true),
        button(o,"close_drawer","",w-0.123,y,0.104,t,0.01,"#00000000"),
        symbol(o,19,"icon:close",w-0.093,y+t*0.5-0.022,0.044,"#D7D1EE")];
    for (name,i) in [tr(o.en,"常规","General"),tr(o.en,"界面","Interface"),tr(o.en,"资源","Resources")] {
        let by=y+i*t*1.12;
        let color=if s.category==i {"#FFFFFF"} else {"#B6A4D9"};
        if s.category==i {p.push(box(left-0.027,by+0.019,0.006,t-0.038,"#966FFF",0.003));}
        p.push(symbol(o,[0,3,9][i],["icon:settings","stack","folder"][i],left,by+t*0.5-0.02,0.04,color));
        p.push(label(name,left+0.07,by,0.148,t,0.423*o.font,color,0.0,true));
        p.push(button(o,"cat"+i,"",left-0.014,by,rail-left,t,0.007,"#00000000"));
    }
    y+=t;
    if s.category==1 {
        p.push(label(tr(o.en,"界面缩放   ","UI scale   ")+(o.scale*100.0).round().to_int()+"%",x,y,span,t,0.415,"#DAD5EB",0.0,true));
        y+=t;
        p.push(#{kind:"slider",id:"scale",rect:[x,y,span,t],color:"#524D64",fg:"#8564ED",radius:0.009,value:(o.scale-0.8)/0.2});
        y+=t;
    } else {
        let names=if s.category==0 {[tr(o.en,"游戏设置","Game settings"),tr(o.en,"插件管理","Plugins")]} else {[tr(o.en,"资源包","Resource packs"),tr(o.en,"导入或下载谱面","Download or import")]};
        let dest=if s.category==0 {["settings","plugins"]} else {["respack","native_library"]};
        p.push(label(if s.category==0 {tr(o.en,"常规    /    快捷操作","General    /    Shortcuts")} else {tr(o.en,"资源    /    谱面与外观","Resources    /    Charts & skins")},x,y,span,t,0.409,"#DAD5EB",0.0,true));
        y+=t;
        for (name,i) in names {
            let b=action(o,"open"+i,dest[i],name,x,y,span,t,0.415);
            b.color=if i==0 {"#5A36C7"} else {"#DA8C09"};
            p.push(b);
            if o.atlas {p.push(motif(x,y,span,t,"#FFFFFF26"));}
            y+=t+0.009;
        }
    }
    if s.category!=2 {
        for (name,i) in [tr(o.en,"选曲背景随曲绘","Chart artwork"),tr(o.en,"界面动效","Animations")] {
            let enabled=if i==0 {o.art} else {o.motion};
            let by=y+0.012;
            p.push(box(x,by,span,t-0.006,"#292732",0.008));
            p.push(label(name,x+0.021,by,span-0.18,t,0.385,"#F4F0FB",0.0,false));
            p.push(box(x+span-0.127,by+t*0.5-0.02,0.098,0.04,if enabled {"#8B65ED"} else {"#514964"},0.02));
            p.push(box(x+span-if enabled {0.065} else {0.12},by+t*0.5-0.014,0.029,0.028,"#FFFFFF",0.014));
            let b=button(o,if i==0 {"artwork"} else {"motion"},"",x,by,span,t,0.009,"#00000000");
            if i==1 && o.reduced {b.disabled=true;}
            p.push(b);y+=t;
        }
    }
    let note=if o.reduced {tr(o.en,"系统已开启减弱动效","Reduced motion is on")} else {tr(o.en,"在插件管理中可保存界面状态","Save your layout in Plugins")};
    p.push(label(note,x,y+0.018,span,t*0.52,0.312,"#ADA5C4",0.0,false));
    [scrim(o,"dismiss",w,2-w,"#0607108C"),enter(o,group(0,0,w,o.h,p),"drawer",-0.124,0,0)]
}
// A card keeps its native chart token. Selecting a card never launches a game.
fn browser(o,s,ctx) {
    let t=if o.h-o.bottom<0.844 {0.085} else {max(0.078,o.touch)};
    let x=max(o.edge,if o.compact {0.097} else {0.151});
    let w=2-2*x;
    let l=x+0.039;
    let width=w-0.078;
    let t0=o.top;
    let y=t0+t;
    let cols=if s.list {1} else if o.compact {2} else {3};
    let rows=cols*if o.compact {2} else {3};
    s=paging(s,ctx.events,rows);
    let q=query(o,s,ctx,s.start,rows);
    s.start=q.offset;
    let c=();
    if q.total>0 {c=q.items[0];}
    s.focus=s.start;
    let search=if ctx.search=="" {tr(o.en,"输入曲名、曲师或谱师","Search for a song, artist or mapper")} else {ctx.search};
    let p=[box(x,t0,w,o.h-t0,"#20262AEF",0),
        box(x,t0,w,t,"#12181B",0),
        symbol(o,4,"stack",l,t0+t*0.5-0.021,0.042,"#DDE6EB"),
        label(tr(o.en,"谱面列表","Charts"),l+0.071,t0,0.28,t,0.44,"#FAFBFF",0.0,true),
        label(q.total+tr(o.en," 个匹配项"," results"),l+0.38,t0,0.354,t,0.36,"#A0DBEB",0.0,false),
        action(o,"native","native_library",tr(o.en,"下载 / 导入","Get charts"),x+w-0.474,t0,0.316,t,0.353),
        button(o,"close_browser","",x+w-0.148,t0,0.148,t,0,"#00000000"),
        symbol(o,19,"icon:close",x+w-0.098,t0+t*0.5-0.021,0.042,"#FFFFFF"),
        button(o,"search","search",l,y+0.007,width,t,0.009,"#151B1EF9"),
        label(search,l+0.022,y+0.007,width-0.13,t,0.389,"#D1DBE1",0.0,false),
        symbol(o,14,"icon:search",l+width-0.076,y+t*0.5-0.015,0.045,"#FFFFFF")];
    y+=t+0.013;
    if o.filters {
        p.push(label(tr(o.en,"游玩","Played"),l,y,0.138,t,0.354,"#F4F4F5",0.0,true));
        for (name,i) in [tr(o.en,"全部","All"),tr(o.en,"已玩","Played"),tr(o.en,"未玩","Unplayed"),tr(o.en,"全连","FC")] {
            let b=action(o,"record"+i,"",name,l+0.15+i*0.166,y,0.162,t,0.36);
            b.fg=if i==s.status {"#FFDC64"} else {"#ACD4E6"};
            p.push(b);
        }
        p.push(label(tr(o.en,"难度 ≥ ","Level ≥ ")+s.min_level,l+0.86,y,0.193,t,0.36,"#FFFFFF",0.0,false));
        p.push(#{kind:"slider",id:"difficulty",rect:[l+1.072,y,width-1.09,t],color:"#4D5960",fg:"#6FC3D3",value:s.min_level/18.0,radius:0.007});
        y+=t;
    }
    p.push(box(x,y,w,t,"#333B40",0));
    p.push(label(tr(o.en,"排序","Sort"),l,y,0.13,t,0.354,"#FFFFFF",0.0,true));
    for (name,i) in [tr(o.en,"默认","Default"),tr(o.en,"曲名","Title"),tr(o.en,"难度","Level"),tr(o.en,"分数","Score"),tr(o.en,"准确率","Acc.")] {
        let b=action(o,"sort"+i,"",name,l+0.148+i*0.192,y,0.189,t,0.355);
        if i==s.order {b.fg="#D5F5FF";b.color="#48585F";}
        p.push(b);
    }
    p.push(action(o,"reset","",tr(o.en,"重置","Reset"),l+width-0.43,y,0.198,t,0.348));
    p.push(action(o,"layout","",if s.list {tr(o.en,"网格","Grid")} else {tr(o.en,"列表","List")},l+width-0.207,y,0.207,t,0.348));
    y+=t+0.013;
    let bottom=o.h-o.bottom-t;
    let gap=0.012;
    let step=(bottom-y)/if o.compact || q.total<=cols*2 {2} else {3};
    let ch=step-gap;
    let cw=(width+gap)/cols-gap;
    let f=o.font;
    for (item,i) in q.items {
        let bx=l+(i%cols)*(cw+gap);
        let by=y+(i/cols)*step;
        let pad=min(0.145,ch*0.86);
        let dx=bx+pad+0.018;
        let tw=cw-pad-0.034;
        let pick=button(o,"card"+i,"select",bx,by,cw,ch,0.012,"#00000000");
        pick.chart=item.key;
        if o.enhanced {pick.scroll="songs";}
        p.push(picture(item.cover,bx,by,cw,ch,0.012));
        p.push(box(bx+pad,by,cw-pad,ch,"#314047DF",0.01));
        p.push(label(item.name,dx,by+ch*0.012,tw,ch*0.372,min(0.48*f,ch*4.08),"#FFFFFF",0.0,true));
        p.push(label(item.composer,dx,by+ch*0.354,tw,ch*0.287,min(0.391*f,ch*3.35),"#E6EEF2",0.0,false));
        p.push(label(item.level+"    "+item.charter,dx,by+ch*0.659,tw,ch*0.283,min(0.367*f,ch*3.12),tone(item.difficulty),0.0,true));
        p.push(pick);
        if item.key==s.pick {c=item;s.focus=s.start+i;}
    }
    let pages=max(1,(q.total+rows-1)/rows);
    let prev=action(o,"prev","",tr(o.en,"上页","Prev"),l,bottom,0.171,t,0.358);
    let next=action(o,"next","",tr(o.en,"下页","Next"),l+0.352,bottom,0.171,t,0.358);
    prev.disabled=s.start==0;next.disabled=s.start+rows>=q.total;
    p.push(prev);p.push(next);
    p.push(label((1+s.start/rows)+" / "+pages,l+0.171,bottom,0.181,t,0.347,"#C3CED7",0.5,true));
    if c!=() {
        s.pick=c.key;
        let i=s.focus-s.start;
        let border=box(l+(i%cols)*(cw+gap),y+(i/cols)*step,cw,ch,"#00000000",0.012);
        border.border="#FFDB64";border.stroke=0.004;p.push(border);
        p.push(label(c.name,l+0.55,bottom,width-1.183,t,0.369,"#FFD86B",0.0,true));
        let choose=action(o,"library","library",tr(o.en,"进入选曲","Select"),l+width-0.598,bottom,0.274,t,0.37);
        choose.color="#5E43B7";p.push(choose);
        let fast=action(o,"quick","play",tr(o.en,"开始游玩","Play"),l+width-0.307,bottom,0.279,t,0.37);
        fast.color="#CD307F";p.push(play_button(o,s,c,fast));
    } else {
        p.push(label(if ctx.library.count==0 {tr(o.en,"暂无本地谱面，请先下载或导入","Download or import a chart to get started")} else {tr(o.en,"没有匹配的谱面，请修改搜索或重置筛选","No results. Try another search or reset filters.")},l,y,width,bottom-y,0.398,"#ECEFF3",0.5,true));
    }
    let n=toolbar(o,false,s.mode);
    n.push(scrim(o,"dismiss",0,2.0,"#07090CAC"));
    let shield=scrim(o,"grid",x,w,"#00000000");
    if o.enhanced {shield.scroll="songs";}
    n.push(shield);
    n.push(enter(o,group(0,0,2,o.h,p),"browser",0,-0.025,0));
    frame(o,s,c,n,false)
}
fn paging(s,events,rows) {
    if rows!=s.rows {s.start=(s.focus/rows)*rows;s.rows=rows;}
    for e in events {
        if e.kind=="scroll_to" && e.id=="songs" {s.start=e.index;}
        if e.id=="locate" {s.start=max(0,s.focus-rows/2);}
        if e.kind=="drag" {s=legacy_gesture(s,e,rows);}
        if e.kind=="select" {s.pick=e.chart;}
        if e.kind=="search" {s.start=0;}
        if e.id=="order" {s.order=(s.order+1)%5;s.start=0;}
        if e.id=="status" {s.status=(s.status+1)%4;s.start=0;}
        for i in 0..5 {
            if e.id=="sort"+i {s.order=i;s.start=0;}
            if e.id=="record"+i {s.status=i;s.start=0;}
        }
        if e.id=="difficulty" {s.min_level=(e.value*18.0).round().to_int();s.start=0;}
        if e.id=="reset" || e.id=="clear" {s.min_level=0;s.status=0;s.order=0;s.start=0;}
        if e.id=="prev" {s.start=max(0,s.start-rows);}
        if e.id=="next" {s.start+=rows;}
        if e.kind=="scroll" && e.id=="songs" {s.start=max(0,s.start+rows*e.steps);}
    }
    s
}
fn home(o,s,ctx) {
    if s.mode=="browse" {return browser(o,s,ctx);}
    let c=library_get(s.pick);
    if c==() {c=library_get(ctx.selected);}
    if c==() && ctx.library.count>0 {c=library_query(0,1,"","default").items[0];}
    let n=ribbon(o,s,c);
    if !s.folded {n+=toolbar(o,false,s.mode);}
    if s.mode=="settings" {n+=drawer(o,s);}
    frame(o,s,c,n,false)
}

fn tone(d) {
    if d>=15.0 {return "#FF719F";}
    if d>=13.0 {return "#FFD166";}
    if d>=10.0 {return "#AD90FF";}
    if d>=7.0 {return "#77DAFF";}
    "#59F5C3"
}
fn score_text(score) {
    let t=""+score;
    if score<1000 {return t;}
    if score<1000000 {return t.sub_string(0,t.len-3)+","+t.sub_string(t.len-3,3);}
    "1,000,000"
}
fn accuracy(n) {
    let v=(n*10000.0).round().to_int();
    ""+(v/100)+"."+if v%100<10 {"0"+(v%100)+"%"} else {""+(v%100)+"%"}
}
fn info_card(o,c,s,footer) {
    let x=o.edge*0.83;
    let w=0.982;
    let h=footer-o.top;
    let a=min(0.313,h*0.395);
    let f=o.font;
    let l=tone(c.difficulty);
    let parts=[
        panel(-0.071,0,w+0.078,a,"#1C2226CB"),
        panel(-0.081,a*0.63,w+0.045,a*0.37,"#1E2428ED"),
        badge(if c.id==() {tr(o.en,"本地","Local")} else {tr(o.en,"已下载","Saved")},x,a*0.08,0.102,0.035,0.016,0.305,"#BAF778","#192421"),
        label(c.name,x,a*0.209,w-x-0.074,a*0.251,if o.compact {0.628} else {0.778*f},"#FFFFFF",0.0,false),
        label(c.composer,x,a*0.448,w-x-0.076,a*0.176,0.426*f,"#EEEEF2",0.0,true),
        badge("★ "+c.difficulty,x,a*0.815-0.021,0.134,0.042,0.021,0.353,"#212364","#FFDC61"),
        label(c.level,x+0.154,a*0.66,0.19,a*0.3,0.407*f,l,0.0,true),
        label(tr(o.en,"谱师   ","By   ")+c.charter,x+0.344,a*0.66,w-x-0.452,a*0.3,0.37*f,"#E7EBF2",0.0,false)
    ];
    let tab=max(o.touch,0.075);
    let scores=[];
    if o.scores && s.tab==0 {scores=library_scores(c.key,if s.rank_acc {"accuracy"} else {"score"});}
    if scores.len==0 && c.has_record {
        scores.push(#{score:c.score,accuracy:c.accuracy,full_combo:c.full_combo,max_combo:0});
    }
    let active=s.tab==0;
    let ranks=action(o,"ranks","",tr(o.en,"本地排行","Rankings"),x-0.021,a,0.199,tab,0.387*f);
    let details=action(o,"meta","",tr(o.en,"详情","Details"),x+0.184,a,0.138,tab,0.387*f);
    parts.push(panel(-0.058,a,0.446,tab,"#0D151C92"));
    parts.push(ranks);parts.push(details);
    parts.push(box(x+if active {0.0} else {0.219},a+tab-0.006,if active {0.151} else {0.073},0.004,"#79DEFF",0.002));
    if active && scores.len>1 {
        parts.push(panel(0.663,a+0.009,0.237,tab-0.018,"#1A2229E8"));
        parts.push(action(o,"rank_sort","",if s.rank_acc {tr(o.en,"按准确率","By accuracy")} else {tr(o.en,"按分数","By score")},0.663,a,0.237,tab,0.354*f));
    }
    let y=a+tab+0.012;
    let space=h-y-0.019;
    if active && scores.len>0 {
        let count=if o.compact {3} else {5};
        let step=min(0.116,space/min(count,5));
        for (r,i) in scores {
            if i>=count {break;}
            let bx=x+0.016-0.014*i;
            let by=y+step*i;
            let rh=step-0.006;
            let accent=if i==0 {"#E83D93"} else {"#282E39D4"};
            let grade=if r.full_combo {"FC"} else if r.score>=960000 {"V"} else if r.score>=920000 {"S"} else if r.score>=880000 {"A"} else {"–"};
            parts.push(panel(bx,by,0.815,rh,"#111923AE"));
            if o.atlas {
                let rank=panel(bx,by,0.097,rh,accent);
                rank.text="#"+(i+1);rank.size=0.411*f;rank.bold=true;
                parts.push(rank);
                let tail=box(bx+0.423,by,0.357,rh,"#0EA6B000",0.007);
                tail.end_color="#00B9C6B5";
                parts.push(tail);
            } else {
                parts.push(panel(bx,by,0.097,rh,accent));
                parts.push(label("#"+(i+1),bx,by,0.097,rh,0.393*f,"#FFFFFF",0.5,true));
            }
            let combo=if r.max_combo>0 {""+r.max_combo+tr(o.en," 连击"," combo")} else {tr(o.en,"个人最佳","Personal best")};
            parts.push(label(combo,bx+0.116,by,0.156,rh,0.36*f,"#E8EAF1",0.0,false));
            parts.push(label(accuracy(r.accuracy),bx+0.274,by,0.151,rh,0.376*f,"#F5F5F9",0.0,false));
            parts.push(label(score_text(r.score),bx+0.45,by,0.263,rh,0.583*f,"#FFFFFF",1.0,false));
            let end=panel(bx+0.739,by,0.101,rh,"#01AFBCD9");
            if o.atlas {
                end.text=grade;end.size=0.439*f;end.bold=true;
                end.fg=if grade=="S" {"#FFED88"} else {"#FFFFFF"};
                parts.push(end);
            } else {
                parts.push(end);
                parts.push(label(grade,bx+0.739,by,0.101,rh,0.446*f,"#FFFFFF",0.5,true));
            }
        }
    } else {
        let bh=min(0.211,space);
        parts.push(panel(x-0.016,y,0.823,bh,"#161D27BF"));
        parts.push(picture(c.cover,x+0.014,y+0.016,0.23,bh-0.032,0.009));
        let tx=x+0.27;
        parts.push(label(if active {tr(o.en,"暂无本地成绩","No local scores")} else {tr(o.en,"谱面信息","Chart details")},tx,y+bh*0.09,0.474,bh*0.285,0.446*f,"#FFFFFF",0.0,true));
        parts.push(label(tr(o.en,"曲绘   ","Art   ")+if c.illustrator=="" {"—"} else {c.illustrator},tx,y+bh*0.38,0.481,bh*0.226,0.353*f,"#D1DBE6",0.0,false));
        parts.push(label(if c.has_record {tr(o.en,"最佳   ","Best   ")+score_text(c.score)+"   "+accuracy(c.accuracy)} else {tr(o.en,"谱师   ","By   ")+c.charter},tx,y+bh*0.62,0.477,bh*0.248,0.366*f,"#F0F5FA",0.0,false));
    }
    enter(o,group(0,o.top,w,h,parts),c.key,-0.024,0,0)
}

fn song_row(o,item,i,active,x,y,w,h) {
    let lead=if active {0.033} else {0.026};
    let gap=if active {0.007} else {0.003};
    let base=box(0,0,w,h,if active {"#242080"} else {"#18135F"},0.014);
    if active {base.border="#FFDD73";base.stroke=0.003;}
    let art=picture(item.cover,lead,0,w-lead,h,0.012);
    let tint=box(lead,0,w-lead,h,if active {"#191223ED"} else {"#080E18FA"},0.012);
    tint.end_color=if active {"#09111A23"} else {"#111A293B"};
    let b=if o.enhanced {
        let select=button(o,"row"+i,"select",0,-gap*0.5,w,h+gap,0.011,"#00000000");
        select.chart=item.key;select.scroll="songs";
        select
    } else {
        #{kind:"drag",id:item.key,rect:[0,-gap*0.5,w,h+gap],radius:0.011,color:"#00000000"}
    };
    let tx=lead+0.019;
    let tw=w-tx-o.edge*0.87-if o.curve {0.061} else {0.0};
    let f=o.font;
    let detail=if o.atlas {0.248} else {0.0};
    let contents=[base,art,tint,
        label(item.name,tx,h*0.012,tw-0.156+detail*0.5,h*0.392,min(h*4.25,0.458*f),"#FFFFFF",0.0,true),
        label(item.composer,tx,h*0.373,tw-0.141+detail*0.5,h*0.295,min(h*3.45,0.37*f),"#F7F9FC",0.0,false),
        label(item.level+"  ·  "+item.charter,tx+detail,h*0.656,tw-max(detail,0.152),h*0.307,min(h*3.32,0.358*f),if o.atlas {"#F4F7FF"} else {tone(item.difficulty)},0.0,true)];
    if o.filters {
        if active {contents.push(symbol(o,1,"wave",0.001,(h-lead)*0.5,lead,"#FFDE46"));}
        if o.atlas {
            contents.push(badge("★ "+item.difficulty,tx,h*0.655,0.111,h*0.314,0.016,0.332*f,"#16155DF9","#FFDE53"));
            // Each cell represents two levels. Clip the coloured scale to the chart's actual difficulty.
            let bars=min(10,max(1,(item.difficulty*0.5).round().to_int()));
            contents.push(#{kind:"image",image:"symbols",fit:"stretch",rect:[tx+0.121,h*0.697,0.011*bars,h*0.227],
                region:[0,0.872,0.025*bars,0.09]});
        } else {
            contents.push(badge("★ "+item.difficulty,tx+tw-0.134,h*0.23,0.132,h*0.54,0.019,0.359*f,"#141456F2","#FFDE53"));
        }
    } else {
        contents.push(label(""+item.difficulty,tx+tw-0.131,h*0.23,0.121,h*0.54,0.42*f,"#FFFFFF",0.5,true));
    }
    contents.push(b);
    let node=group(x,y,w,h,contents);
    if active {node=enter(o,node,"active"+item.key,0.082,0,0);}
    node
}
// Earlier v7 clients expose drag deltas. Handle taps here, keeping play on a separate native button.
fn legacy_gesture(s,e,rows) {
    if e.phase=="start" {
        s.finger=e.id;s.dx=0.0;s.dy=0.0;s.moved=false;
    } else if s.finger==e.id {
        s.dx+=e.dx;s.dy+=e.dy;
        if s.dx*s.dx+s.dy*s.dy>=0.045*0.045 {s.moved=true;}
        if e.phase=="end" {
            if !s.moved && e.id!="list_space" {
                s.pick=e.id;
            } else if abs(s.dy)>=0.045 && abs(s.dy)>abs(s.dx) {
                s.start=max(0,s.start+if s.dy<0.0 {rows} else {-rows});
            }
        }
        if e.phase=="cancel" || e.phase=="end" {s.finger="";}
    }
    s
}

fn query(o,s,ctx,start,limit) {
    let order=["default","name","-difficulty","-score","-accuracy"][s.order];
    if o.filters && (s.min_level>0 || s.status>0) {
        let record=["all","played","unplayed","full_combo"][s.status];
        return library_query(start,limit,ctx.search,order,#{min_difficulty:s.min_level.to_float(),record:record});
    }
    library_query(start,limit,ctx.search,order)
}
fn controls(o,s,search,total) {
    let top=o.top+0.006;
    let t=o.touch;
    let full=o.filters && !o.compact;
    let f=o.font;
    let x=1.046;
    let r=2.0-o.edge*0.51;
    let sw=if full {r-x} else {r-x-0.291};
    let title=if search=="" {tr(o.en,"搜索曲名、曲师或谱师","Search for a song, artist or mapper")} else {search};
    let n=[panel(x,top,sw,t-0.003,"#282F33FC"),
        button(o,"search","search",x,top,sw,t,0.009,"#00000000"),
        label(title,x+0.041,top+t*0.028,sw-0.15,t*0.55,0.416*f,if search=="" {"#BACAD1"} else {"#FFFFFF"},0.0,false),
        label(""+total+tr(o.en," 个匹配项"," results"),x+0.041,top+t*0.52,sw-0.16,t*0.406,0.307*f,"#FFD83E",0.0,true),
        symbol(o,14,"icon:search",x+sw-0.084,top+t*0.5-0.022,0.042,"#FFFFFF")];
    let oy=if full {top+2*t} else {top};
    let ox=if full {x-0.029} else {x+sw+0.005};
    let ow=if full {0.32} else {r-ox};
    n.push(panel(ox,oy+0.004,ow,t-0.008,"#1E2427F5"));
    let order=[tr(o.en,"默认","Default"),tr(o.en,"曲名","Title"),tr(o.en,"难度","Level"),tr(o.en,"分数","Score"),tr(o.en,"准确率","Acc.")][s.order];
    n.push(action(o,"order","",tr(o.en,"排序    ","Sort   ")+order,ox,oy,ow,t,0.355*f));
    if o.filters {
        let sy=top+t;
        let sx=x-0.014;
        let sw=if full {r-sx} else {r-sx-0.29};
        let wx=sx+0.19;
        let ww=sw-0.248;
        n.push(panel(sx,sy+0.004,sw,t-0.008,"#30383DF5"));
        n.push(label(tr(o.en,"难度 ≥ ","Level ≥ ")+s.min_level,sx+0.017,sy,0.168,t,0.353*f,"#FFFFFF",0.5,true));
        n.push(#{kind:"image",image:"spectrum",fit:"stretch",rect:[wx,sy+t*0.24,ww,t*0.52],radius:0.007});
        n.push(#{kind:"slider",id:"difficulty",rect:[wx,sy,ww,t],color:"#00000000",fg:"#00000000",value:s.min_level/18.0});
        let rx=if full {ox+ow+0.01} else {sx+sw+0.008};
        let ry=if full {oy} else {sy};
        let rw=if full {0.323} else {r-rx};
        let kind=[tr(o.en,"全部","All"),tr(o.en,"已玩","Played"),tr(o.en,"未玩","Unplayed"),tr(o.en,"全连","FC")][s.status];
        n.push(panel(rx,ry+0.004,rw,t-0.008,"#23292DF5"));
        n.push(action(o,"status","",tr(o.en,"成绩    ","Play   ")+kind,rx,ry,rw,t,0.355*f));
        if full {
            n.push(panel(rx+rw+0.01,oy+0.004,r-rx-rw-0.01,t-0.008,"#252F35F5"));
            n.push(action(o,"reset","",tr(o.en,"重置筛选","Reset filters"),rx+rw+0.01,oy,r-rx-rw-0.01,t,0.351*f));
        }
    }
    n
}
fn dock(o,s,c,rows,total,footer) {
    let h=o.h;
    let left=o.edge*0.7;
    let t=h-o.bottom-footer;
    let n=[box(0,footer+0.013,2,h-footer-0.013,"#202528FA",0)];
    let labels=[tr(o.en,"返回","Back"),tr(o.en,"详情 / 模组","Details"),tr(o.en,"随机","Random"),tr(o.en,"设置","Settings")];
    let keys=["back","detail","shuffle","settings"];
    if o.mods {
        let count=if s.mod_chart==c.key {s.mod_list.len} else {c.mods.len};
        labels[1]=if count==0 {tr(o.en,"模组","Mods")} else {tr(o.en,"模组  ","Mods  ")+count};
        keys[1]="mods";
    }
    let colors=["#DD319D","#AFFE69","#60D4FD","#A38AF7"];
    let tiles=["#DD319D","#37483E","#33444F","#3D3D50"];
    let icons=["icon:back","stack","shuffle","icon:settings"];
    for i in 0..4 {
        let x=left+[0.0,0.337,0.605,0.815][i];
        let w=[0.301,0.257,0.201,0.201][i];
        n.push(panel(x,footer,w,t+if i==0 {-0.01} else {o.bottom+0.006},tiles[i]));
        let b=button(o,keys[i],if i==2 || keys[i]=="mods" {""} else {keys[i]},x,footer,w,t,0.009,"#00000000");
        if keys[i]=="detail" {b.chart=c.key;}
        n.push(b);
        let d=0.041;
        if i==0 {
            n.push(symbol(o,15,icons[i],x+0.064,footer+t*0.5-0.025,d,"#FFFFFF"));
            n.push(label(labels[i],x+0.118,footer-0.004,0.15,t,0.423*o.font,"#FFFFFF",0.0,true));
        } else {
            n.push(symbol(o,[15,16,17,0][i],icons[i],x+(w-d)*0.5+0.004,footer+0.012,d,colors[i]));
            n.push(label(labels[i],x,footer+0.053,w,t-0.049,0.354*o.font,"#FFFFFF",0.5,true));
            n.push(box(x+0.017,h-0.006,w-0.042,0.006,colors[i],0.003));
        }
    }
    let px=1.161;
    if o.scroll {
        let locate=action(o,"locate","",tr(o.en,"定位当前","Locate"),px,footer+0.012,0.28,t-0.012,0.388*o.font);
        locate.fg="#AFE5F6";
        n.push(locate);
        n.push(label(c.name,px+0.291,footer+0.012,0.264,t-0.012,0.342*o.font,"#E4E8EC",0.0,false));
    } else {
        let prev=action(o,"prev","",tr(o.en,"上页","Prev"),px,footer,0.161,t,0.366*o.font);
        let next=action(o,"next","",tr(o.en,"下页","Next"),px+0.367,footer,0.161,t,0.366*o.font);
        prev.disabled=s.start==0;next.disabled=s.start+rows>=total;
        n.push(prev);n.push(next);
        n.push(label(""+(1+s.start/rows)+"  /  "+((total+rows-1)/rows),px+0.163,footer,0.2,t,0.352*o.font,"#DCE3E6",0.5,true));
    }
    let cx=1.965-o.edge;
    let cy=h-o.bottom-0.022;
    n.push(disk(o,cx,cy,0.271*o.scale,false));
    let start=circle_action(o,"play","play",cx,cy,0.193);
    n.push(play_button(o,s,c,start));
    n
}

// All modifier names below refer to Phira's native Mods. The host owns conflicts,
// game launch and score eligibility. Only one chart has a temporary override.
fn mod_page(o,s,ctx,c,q) {
    let current=if s.mod_chart==c.key {s.mod_list} else {c.mods};
    let info=play_mods(current,"");
    for e in ctx.events {
        if e.id=="save_preset" {s.preset=info.active;}
        if e.id=="mod_filter" {s.mod_only= !s.mod_only;}
        if e.id=="original" {s.mod_chart="";info=play_mods(c.mods,"");}
        if e.id=="clear_mods" || e.id=="use_preset" || (e.id.starts_with("mod_") && e.id!="mod_filter") {
            if e.id=="clear_mods" {info=play_mods([],"");s.mod_only=false;}
            else if e.id=="use_preset" {info=play_mods(s.preset,"");}
            else {info=play_mods(info.active,e.id.sub_string(4));}
            s.mod_chart=c.key;s.mod_list=info.active;
        }
    }
    let names=info.active;
    let behavior=if names.contains("note_tap") {"Tap"} else if names.contains("note_drag") {"Drag"} else if names.contains("note_flick") {"Flick"} else {tr(o.en,"原始","Default")};
    let data=[
        [["save_preset",tr(o.en,"保存组合","Save preset"),tr(o.en,"保存当前模组","Save active mods"),"+"],
         ["use_preset",tr(o.en,"我的预设","My preset"),if s.preset.len>0 {""+s.preset.len+tr(o.en," 项 · 点击套用"," · Tap to apply")} else {tr(o.en,"尚未保存","No preset yet")},"01"],
         ["original",tr(o.en,"谱面默认","Chart defaults"),tr(o.en,"还原原生选择","Restore mods"),"R"],
         ["mod_note_behavior",tr(o.en,"音符行为","Note type"),behavior+tr(o.en," · 点击切换"," · Tap to cycle"),"NT"],
         ["detail",tr(o.en,"原生详情","Details"),tr(o.en,"试听与练习","Preview or practice"),"…"]],
        [["mod_no_fail",tr(o.en,"无伤模式","No fail"),tr(o.en,"失败后继续游玩","Keep playing"),"NF"],
         ["mod_fullscreen_judge",tr(o.en,"全屏判定","Full screen"),tr(o.en,"忽略横向位置","Tap anywhere"),"FS"],
         ["mod_no_combo_score",tr(o.en,"去连击分","No combo"),tr(o.en,"只按准确率计分","Accuracy only"),"AC"],
         ["mod_perfect_sound",tr(o.en,"正解音","Hit sounds"),tr(o.en,"按谱面播放音效","Follow chart timing"),"PS"],
         ["mod_milthm","Milthm",tr(o.en,"长条可共用触点","Share hold inputs"),"ML"]],
        [["mod_strict_judge",tr(o.en,"严格判定","Strict timing"),tr(o.en,"收紧判定窗口","Tighter windows"),"SJ"],
         ["mod_instant_death_fc",tr(o.en,"突然死亡","Sudden death"),tr(o.en,"断连立即结束","Keep your combo"),"FC"],
         ["mod_instant_death_ap",tr(o.en,"完美挑战","Perfect"),tr(o.en,"非完美立即结束","Perfect hits only"),"AP"],
         ["mod_fade_in",tr(o.en,"上隐","Fade in"),tr(o.en,"靠近判定线显现","Reveal near line"),"FI"],
         ["mod_fade_out",tr(o.en,"下隐","Fade out"),tr(o.en,"靠近判定线消失","Hide near line"),"FO"]],
        [["mod_autoplay",tr(o.en,"自动游玩","Autoplay"),tr(o.en,"观看自动演示","Watch the chart"),"AT"],
         ["mod_flip_x",tr(o.en,"镜像","Mirror"),tr(o.en,"左右翻转谱面","Flip horizontally"),"MX"],
         ["mod_nightcore","Nightcore",tr(o.en,"速度 × 1.5","1.5× speed"),"NC"],
         ["mod_rainbow",tr(o.en,"彩虹","Rainbow"),tr(o.en,"彩色视觉效果","Colorful notes"),"RB"],
         ["mod_no_shader",tr(o.en,"无着色器","No shaders"),tr(o.en,"停用谱面特效","Disable effects"),"NS"]]
    ];
    let h=o.h;
    let compact=o.compact;
    let tight=h-o.bottom<0.86;
    let top=if tight {0.0} else {o.top};
    let footer=h-o.bottom-0.106;
    let bar=if compact {0.099} else {0.112};
    let y=top+bar+if compact {0.011} else {0.094};
    let band=if compact {0.063} else {0.074};
    let step=(footer-y-band-0.012)/5.0;
    let edge=max(0.085,o.edge);
    let w=(2-2*edge-0.074)*0.25;
    let accents=["#FFDB68","#B2FB6D","#FF6C70","#65CCFA"];
    let head=[tr(o.en,"个人预设","Presets"),tr(o.en,"练习辅助","Practice"),tr(o.en,"难度挑战","Challenge"),tr(o.en,"演示与外观","Visuals & auto")];
    let n=if tight {[]} else {toolbar(o,true,"")};
    // Keep just the song title and covers visible beneath the modal. No play
    // button or chart selector from the library remains in the hit-test list.
    n.push(panel(-0.07,top,1.03,0.317,"#152322BF"));
    n.push(label(c.name,edge*0.6,top+0.057,0.74,0.089,0.624,"#E5EEE5",0.0,true));
    for (song,i) in q.items {
        n.push(picture(song.cover,1.121,top+0.21+i*0.11,0.88,0.108,0.012));
    }
    n.push(box(0,top,2,h-top,"#0D1712CD",0));
    let p=[box(edge-0.016,top,2.032-2*edge,bar,"#335036",0.018),
        label(tr(o.en,"模组选择","Mods"),edge+0.075,top,0.285,bar,0.468,"#FFFFFF",0.0,true),
        button(o,"close_mods","",2-edge-0.095,top,0.11,bar,0.01,"#00000000"),
        symbol(o,19,"icon:close",2-edge-0.057,top+bar*0.5-0.021,0.042,"#FFFFFF")];
    let fy=if compact {top} else {top+bar+0.006};
    let field_x=if compact {edge+0.364} else {edge+0.026};
    let field_w=if compact {1.407-field_x} else {0.56};
    let field_h=if compact {bar} else {0.082};
    let term=ctx.mod_search.to_lower();
    p.push(panel(field_x,fy+0.007,field_w,field_h-0.014,"#28392E"));
    p.push(button(o,"find_mod","mod_search",field_x,fy,field_w,field_h,0.009,"#00000000"));
    p.push(label(if term=="" {tr(o.en,"搜索模组或缩写","Search mods or codes")} else {ctx.mod_search},field_x+0.034,fy,field_w-0.122,field_h,0.369,"#D4E4D7",0.0,false));
    p.push(symbol(o,14,"icon:search",field_x+field_w-0.076,fy+field_h*0.5-0.018,0.036,"#FFFFFF"));
    let filter=action(o,"mod_filter","",if s.mod_only {tr(o.en,"显示全部","Show all")} else {tr(o.en,"只看已选","Selected")},1.485,fy,0.276,if compact {bar} else {0.082},0.368);
    filter.color=if s.mod_only {"#66964B"} else {"#213B29"};
    p.push(filter);
    if !compact {
        p.push(label(c.name+"    /    "+c.level,edge+0.391,top,1.054,bar,0.381,"#E3F1E5",0.0,true));
        p.push(label(tr(o.en,"只对本曲生效，互斥模组会自动替换。","This chart only. Conflicting mods are replaced."),edge+0.617,fy,0.741,0.076,0.348,"#D2E6D8",0.0,false));
    }
    for k in 0..4 {
        p.push(panel(edge+w*k,y+band-0.009,w+0.043,footer-y-band+0.002,"#2B392FEF"));
    }
    for (column,k) in data {
        let x=edge+0.061+w*k;
        let tone=accents[k];
        p.push(panel(x-0.009,y,w+0.005,band-0.001,tone));
        if o.atlas {p.push(motif(x+0.02,y+0.002,w-0.048,band-0.006,"#151B193B"));}
        p.push(label(head[k],x+0.027,y,w-0.064,band,0.408,"#102119",0.0,true));
        let line=0;
        for (entry,slot) in column {
            let key=entry[0];
            if term!="" && !(entry[1]+" "+entry[3]+" "+key.sub_string(4)).to_lower().contains(term) {continue;}
            let active=if key=="mod_note_behavior" {behavior!=tr(o.en,"原始","Default")} else {names.contains(key.sub_string(4))};
            if s.mod_only && k>0 && !active {continue;}
            let bx=x-0.009-line*0.012;
            let by=y+band+line*step;
            let bw=w-0.017;
            let row=step-0.006;
            let enabled=key!="use_preset" || s.preset.len>0;
            p.push(panel(bx,by+0.003,bw,row,if active {tone} else if enabled {"#415046"} else {"#243028"}));
            let ink=if active {"#15231F"} else if enabled {tone} else {"#92A598"};
            if o.atlas {
                let d=min(step*0.494,0.052);
                p.push(symbol(o,20+k*5+slot,"wave",bx+0.064-d*0.5,by+step*0.093,d,ink));
                p.push(label(entry[3],bx+0.016,by+step*0.545,0.079,step*0.33,0.277,ink,0.5,true));
            } else {
                p.push(label(entry[3],bx+0.022,by,0.079,step,0.348,ink,0.5,true));
            }
            let tx=bx+0.108;
            p.push(label(entry[1],tx,by+step*0.064,bw-0.142,step*0.478,if compact {0.433} else {0.394},if active {"#101D17"} else {"#FFFFFF"},0.0,true));
            p.push(label(entry[2],tx,by+step*0.505,bw-0.142,step*0.403,if compact {0.354} else {0.321},if active {"#24382B"} else {"#D3E1D8"},0.0,false));
            let b=button(o,key,if key=="detail" {"detail"} else {""},bx,by,bw,step,0.008,"#00000000");
            b.disabled= !enabled;
            if key=="detail" {b.chart=c.key;}
            p.push(b);
            line+=1;
        }
        if line==0 {
            p.push(label(if term=="" {tr(o.en,"未选择","None selected")} else {tr(o.en,"无匹配项","No results")},x-0.019,y+band,w,step,0.35,"#A7B6AB",0.5,false));
        }
    }
    p.push(box(0,footer,2,h-footer,"#202A24",0));
    let labels=[tr(o.en,"返回","Back"),tr(o.en,"模组  ","Mods  ")+names.len,tr(o.en,"清除所选","Clear mods"),tr(o.en,"开始游玩","Play")];
    let ids=["mod_back","mod_done","clear_mods","mod_play"];
    for i in 0..4 {
        let x=[edge,0.478,0.765,1.575][i];
        let width=[0.306,0.273,0.308,0.294][i];
        p.push(panel(x,footer,width,0.101,["#D8329E","#AEFA60","#334336","#477D4C"][i]));
        let b=action(o,ids[i],if i==3 {"play"} else {""},labels[i],x,footer,width,0.106,0.399);
        if i==1 {b.fg="#14271A";}
        if i==2 {b.disabled=names.len==0;}
        if i==3 {b=play_button(o,s,c,b);}
        p.push(b);
    }
    p.push(label(if info.unrated {tr(o.en,"所选模组不计成绩","Unranked")} else {tr(o.en,"计分遵循原生规则","Standard scoring")},1.086,footer,0.479,0.106,0.367,
        if info.unrated {"#FFD077"} else {"#CADECD"},0.5,true));
    n.push(enter(o,group(0,0,2,h,p),"mod_panel",0,-0.02,0));
    frame(o,s,c,n,true)
}

fn library(o,s,ctx) {
    let h=o.h;
    let rows=if h-o.bottom<0.833 {3} else if o.compact {4} else if !o.filters || o.scale>0.92 {5} else {6};
    s.folded=false;s.mode="";
    if o.mods {
        for e in ctx.events {
            if e.id=="mods" {s.mod_open=true;}
            if e.id=="close_mods" || e.id=="mod_back" || e.id=="mod_done" {s.mod_open=false;}
        }
    }
    let previous=s.pick;
    s=paging(s,ctx.events,rows);
    let randomize=false;
    let reset=false;
    for e in ctx.events {
        if e.kind=="search" || ["order","status","reset","clear","difficulty","locate","shuffle"].contains(e.id) {reset=true;}
        if e.id=="ranks" {s.tab=0;}
        if e.id=="meta" {s.tab=1;}
        if e.id=="rank_sort" {s.rank_acc= !s.rank_acc;}
        if e.id=="shuffle" {randomize=true;}
    }
    // Only one additional row is needed for both directions of continuous travel.
    let limit=if o.scroll {rows+1} else {rows};
    let q=query(o,s,ctx,s.start,limit);
    if o.scroll && s.start>max(0,q.total-rows) {
        s.start=max(0,q.total-rows);
        if s.start!=q.offset {q=query(o,s,ctx,s.start,limit);}
    }
    s.start=q.offset;
    let c=();
    if q.total>0 {
        for (item,i) in q.items {
            if item.key==s.pick {c=item;s.focus=s.start+i;}
            if item.key==previous && (previous!=s.pick || randomize) {o.previous=item;}
        }
        if c==() && o.scroll && !reset && !randomize && s.pick!="" {
            c=library_get(s.pick);
        }
        if c==() {c=q.items[0];s.focus=s.start;}
        if randomize && q.total>1 {
            let pos=(ctx.time*1009.0).to_int()%q.total;
            if pos==s.focus {pos=(pos+1)%q.total;}
            s.start=if o.scroll {min(max(0,q.total-rows),max(0,pos-rows/2))} else {(pos/rows)*rows};
            q=query(o,s,ctx,s.start,limit);
            s.focus=pos;
            c=q.items[pos-s.start];
        }
        s.pick=c.key;
    }
    let n=toolbar(o,true,"");
    n+=controls(o,s,ctx.search,q.total);
    let y=o.top+0.01+o.touch*if o.filters && !o.compact {3} else if o.filters {2} else {1};
    let footer=h-o.bottom-0.119;
    let space=footer-y;
    if c==() {
        s.mod_open=false;
        let empty=ctx.library.count==0;
        let reset=o.filters && (s.min_level>0 || s.status>0);
        let cy=y+space*0.42;
        n.push(panel(0.389,cy-0.123,1.222,0.328,"#171C25E8"));
        n.push(label(if empty {tr(o.en,"还没有本地谱面","No local charts")} else {tr(o.en,"没有匹配的谱面","No matching charts")},0.5,cy-0.102,1.0,0.119,0.542,"#FFFFFF",0.5,true));
        let b=action(o,"empty",if empty {"native_library"} else {"search"},if empty {tr(o.en,"进入谱面库导入或下载","Download or import charts")} else {tr(o.en,"重新搜索","Search again")},0.671,cy+0.035,0.658,0.112,0.435);
        if reset {
            b.id="reset_empty";
            b.rect=[0.682,cy+0.035,0.295,0.112];b.text=tr(o.en,"重新搜索","Search again");b.size=0.396;
            let clear=action(o,"clear","",tr(o.en,"清除筛选","Clear filters"),1.019,cy+0.035,0.295,0.112,0.396);
            clear.color="#344355";n.push(clear);
        }
        b.color="#D3348F";n.push(b);
        return frame(o,s,c,n,true);
    }
    if o.mods && s.mod_open {return mod_page(o,s,ctx,c,q);}
    n.push(info_card(o,c,s,footer));
    let pane=button(o,"list_space","",1.022,y,0.978,space,0,"#00000000");
    if o.enhanced {pane.scroll="songs";pane.hover="#00000000";} else {pane.kind="drag";}
    n.push(pane);
    let step=space/rows;
    let songs=[];
    for (item,i) in q.items {
        let distance=i.to_float()-(rows-1)*0.5;
        let active=c.key==item.key;
        if active {s.focus=s.start+i;}
        let x=if active {if o.curve {1.025} else {1.045}} else if o.scroll {1.141} else {1.142+0.009*distance*distance};
        let gap=if active {0.007} else {0.003};
        let by=i*step+gap*0.5;
        if o.scroll {
            songs.push(song_row(o,item,i,active,x-1.022,by,2.025-x,step-gap));
        } else {
            n.push(song_row(o,item,i,active,x,y+by,2.025-x,step-gap));
        }
    }
    if o.scroll {
        let list=group(1.022,y,0.978,space,songs);
        list.clip=true;
        list.scroll_list=#{id:"songs",first:s.start,last:max(0,q.total-rows),step:step,reset:reset,reduced:!o.motion};
        if o.curve {list.scroll_list.curve=0.068;}
        n.push(list);
        if q.total>rows {
            let thumb=max(0.045,space*rows/q.total);
            let travel=(space-thumb)/(q.total-rows);
            let marker=box(1.981,y+travel*s.start,0.009,thumb,"#FFFFFFB8",0.004);
            marker.scroll_factor=travel/step;
            n.push(marker);
        }
    }
    n+=dock(o,s,c,rows,q.total,footer);
    frame(o,s,c,n,true)
}
fn on_ui(ctx,settings) {
    if ctx.page!="home" && ctx.page!="library" {return #{refresh_hz:0};}
    let s=ctx.state;
    if !s.contains("folded") {s=#{folded:true,start:0,order:0,rows:5,pick:""};}
    if !s.contains("min_level") {s.min_level=0;s.status=0;s.tab=0;s.rank_acc=false;}
    if !s.contains("mode") {s.mode="";s.category=0;s.list=false;s.focus=0;}
    if !s.contains("mod_chart") {s.mod_chart="";s.mod_list=[];s.mod_open=false;s.preset=[];s.mod_only=false;}
    let enhanced=ctx.contains("features") && ctx.features.button_scroll && ctx.features.hit_circle && ctx.features.hover;
    let scale=0.86;
    if type_of(settings.scale)=="f64" || type_of(settings.scale)=="i64" {scale=max(0.80,min(1.0,settings.scale.to_float()));}
    if ctx.page=="home" {
        s.mod_open=false;
        for e in ctx.events {
            if e.id=="hub" || e.id=="fold" {s.folded= !s.folded;}
            if e.id=="home" || e.id=="close_drawer" || e.id=="close_browser" || e.id=="dismiss" {s.mode="";}
            if e.id=="settings" || e.id=="top_settings" {s.mode=if s.mode=="settings" {""} else {"settings"};}
            if e.id=="browse" || e.id=="browse_top" {s.mode=if s.mode=="browse" {""} else {"browse"};}
            for i in 0..3 {if e.id=="cat"+i {s.category=i;}}
            if e.id=="layout" {s.list= !s.list;s.start=s.focus;s.rows=0;}
            if e.id=="scale" {s.scale=0.8+(e.value*20.0).round()/100.0;}
            if e.id=="artwork" {s.artwork=if s.contains("artwork") {!s.artwork} else {settings.artwork==false};}
            if e.id=="motion" {s.motion=if s.contains("motion") {!s.motion} else {settings.motion==false};}
        }
    }
    if s.contains("scale") {scale=max(0.8,min(1.0,s.scale));}
    let compact=ctx.height<1.035;
    let touch=if compact {0.1} else if ctx.height>1.25 {0.085} else {0.075};
    let language=if settings.contains("language") && settings.language=="en" {"en-US"}
        else if settings.contains("language") && settings.language=="zh" {"zh-CN"}
        else if ctx.contains("locale") {ctx.locale} else {"zh-CN"};
    let o=#{en:!language.starts_with("zh"),
        beat:enhanced && ctx.features.contains("music_beat") && ctx.features.music_beat,
        h:ctx.height,edge:0.089,bottom:0.022,enhanced:enhanced,compact:compact,touch:touch,
        previous:(),clock:enhanced && ctx.features.contains("clock") && ctx.features.clock,
        curve:enhanced && ctx.features.contains("scroll_curve") && ctx.features.scroll_curve,
        atlas:enhanced && ctx.features.contains("image_region") && ctx.features.image_region,
        scroll:enhanced && ctx.features.contains("scroll_list") && ctx.features.scroll_list,
        scale:scale,top:if ctx.page=="home" {touch} else {max(0.098,touch)},font:if compact {1.0} else {max(0.92,scale)},
        filters:enhanced && ctx.library.contains("filters") && ctx.library.filters,
        scores:enhanced && ctx.library.contains("scores") && ctx.library.scores,
        mods:enhanced && ctx.library.contains("mods") && ctx.library.mods,
        reduced:ctx.reduced_motion,motion:!ctx.reduced_motion && settings.motion!=false,art:settings.artwork!=false};
    if s.contains("artwork") {o.art=s.artwork;}
    if s.contains("motion") {o.motion= !o.reduced && s.motion;}
    if ctx.contains("safe_margins") {
        o.edge=min(0.15,max(o.edge,max(ctx.safe_margins[0],ctx.safe_margins[2])+0.012));
        o.bottom=min(0.08,max(o.bottom,ctx.safe_margins[3]+0.005));
    }
    if ctx.page=="library" {return library(o,s,ctx);}
    home(o,s,ctx)
}
