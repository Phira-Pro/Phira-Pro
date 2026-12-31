// Coordinates use the same unit on both axes. The screen is 2 units wide.
fn label(text, x, y, w, size, color) {
    #{ kind: "text", text: text, rect: [x, y, w, 0.07], size: size, color: color, align: [0.0, 0.5] }
}

fn shortcut(id, title, icon, x) {
    #{ kind: "group", rect: [x, 0.555, 0.335, 0.17], children: [
        #{ kind: "button", id: id, open: id, rect: [0, 0, 0.335, 0.17], radius: 0.021,
           color: "#192536", border: "#FFFFFF18", stroke: 0.002 },
        #{ kind: "image", image: "icon:" + icon, rect: [0.027, 0.046, 0.078, 0.078] },
        label(title, 0.117, 0.05, 0.21, 0.49, "#F3F6FF")
    ]}
}

fn defaults() {
    #{ theme: 0, opacity: 0.8, hud: true, native: false, x: 0.0, y: 0.0 }
}

fn on_ui(ctx, settings) {
    let s = ctx.state;
    if !s.contains("theme") { s = defaults(); }
    for e in ctx.events {
        if e.id == "palette" { s.theme = (s.theme + 1) % 3; }
        if e.id == "opacity" { s.opacity = e.value; }
        if e.id == "hud" { s.hud = e.value; }
        if e.id == "native" { s.native = !s.native; }
        if e.id == "reset" { s = defaults(); }
        if e.id == "handle" || e.id == "panel" {
            s.x = max(-1.10, min(0.07, s.x + e.dx));
            s.y = max(-0.15, min(0.03, s.y + e.dy));
        }
    }
    let colors = ctx.assets.palettes[s.theme];
    let accent = colors[0];

    if ctx.page == "game" && s.hud && ctx.game.duration > 0.0 {
        let p = max(0.0, min(1.0, ctx.game.time / ctx.game.duration));
        return #{ nodes: [
            #{ kind: "progress", rect: [0, -0.035, 0.53, 0.009], anchor: [0.5, 1.0],
               color: "#FFFFFF33", fg: accent, value: p, radius: 0.005 }
        ]};
    }
    if ctx.page == "history" {
        return #{ row_h: 0.115, refresh_hz: 0 };
    }
    if ctx.page != "home" && ctx.page != "panel" { return #{ refresh_hz: 0 }; }

    // Switch back to the built-in homepage while moving one of its real controls.
    if s.native && ctx.page == "home" {
        return #{ state: s, refresh_hz: 0,
            slots: #{ play: #{ rect: [1.025, -0.105, 0.795, 0.435], anchor: [0.0, 0.5] } },
            nodes: [
                #{ kind: "button", id: "native", text: "Orbit", rect: [0, 0.04, 0.20, 0.08],
                   anchor: [0.5, 0], radius: 0.04, color: accent, fg: "#0E1B2A", bold: true }
            ]};
    }

    let hero = [
        #{ kind: "button", id: "start", open: "library", rect: [0, 0, 1.055, 0.39],
           radius: 0.025, color: colors[2], end_color: colors[1] },
        label("01   /   LIBRARY", 0.055, 0.035, 0.48, 0.35, accent),
        #{ kind: "text", text: "开始游玩", rect: [0.05, 0.13, 0.58, 0.125], align: [0, 0.5],
           size: 1.18, color: "#F9FCFF", bold: true },
        label("选择谱面", 0.055, 0.27, 0.45, 0.44, "#CEDCE3")
    ];
    for d in [0.52, 0.44, 0.36, 0.28] {
        hero.push(#{ kind: "circle", rect: [0.82 - d/2.0, 0.195 - d/2.0, d, d],
                     color: "#00000000", border: accent, alpha: 0.30, stroke: 0.002 });
    }
    hero.push(#{ kind: "circle", rect: [0.713, 0.088, 0.214, 0.214], color: accent });
    hero.push(#{ kind: "image", image: "icon:play", rect: [0.747, 0.122, 0.146, 0.146], color: "#111D2C" });
    hero.push(#{ kind: "circle", rect: [0.64, 0.117, 0.025, 0.025], color: accent });

    let left = [
        #{ kind: "text", rect: [0, 0, 0.77, 0.094], text: settings.title, align: [0, 0.5],
           bold: true, size: 0.86, color: "#F7FAFF" },
        #{ kind: "group", rect: [0, 0.14, 1.055, 0.39], clip: true, children: hero },
        shortcut("favorites", "收藏", "star", 0.0),
        shortcut("history", "历史", "retry", 0.36),
        shortcut("replays", "回放", "play", 0.72),
        #{ kind: "button", id: "respack", open: "respack", text: "资源包", rect: [0.805, 0.007, 0.25, 0.08],
           color: "#192536", radius: 0.04, fg: "#DEE7F5", size: 0.41 }
    ];
    let panel = [
        #{ kind: "drag", id: "panel", rect: [0, 0, 0.65, 0.585], color: "#233246", end_color: "#172234",
           alpha: 0.25 + 0.75 * s.opacity, radius: 0.025, border: "#FFFFFF33", stroke: 0.002 },
        #{ kind: "drag", id: "handle", rect: [0, 0, 0.65, 0.114], color: "#FFFFFF08", radius: 0.025 },
        label("外观", 0.044, 0.023, 0.30, 0.55, "#F7FAFF"),
        #{ kind: "line", rect: [0.525, 0.051, 0.078, 0], color: "#93A5B9", stroke: 0.004 },
        #{ kind: "line", rect: [0.525, 0.065, 0.078, 0], color: "#93A5B9", stroke: 0.004 },
        label("主题色", 0.044, 0.145, 0.25, 0.43, "#D4DFEF"),
        #{ kind: "button", id: "palette", text: ["薄荷", "暖杏", "暮蓝"][s.theme], rect: [0.425, 0.145, 0.18, 0.07],
           radius: 0.035, color: accent, fg: "#0F1825", size: 0.38 },
        label("不透明度", 0.044, 0.245, 0.23, 0.43, "#D4DFEF"),
        #{ kind: "slider", id: "opacity", rect: [0.27, 0.245, 0.335, 0.07],
           color: "#596679", fg: accent, radius: 0.007, value: s.opacity },
        label("局内进度条", 0.044, 0.345, 0.36, 0.43, "#D4DFEF"),
        #{ kind: "toggle", id: "hud", rect: [0.48, 0.346, 0.125, 0.068], checked: s.hud, color: "#596679", fg: accent },
        #{ kind: "button", id: "native", text: if s.native { "启用星轨首页" } else { "切回原首页" }, rect: [0.044, 0.46, 0.345, 0.085],
           color: "#FFFFFF10", fg: "#E3ECFF", size: 0.42, radius: 0.015 },
        #{ kind: "button", id: "reset", text: "重置", rect: [0.41, 0.46, 0.195, 0.085],
           color: "#FFFFFF10", fg: "#E3ECFF", size: 0.42, radius: 0.015 }
    ];
    if ctx.page == "panel" {
        return #{ state: s, refresh_hz: 0,
            behind: [#{ kind: "rect", rect: [0, 0, ctx.width, ctx.height], color: "#0E1827", end_color: "#090F19", vertical: true }],
            nodes: [#{ kind: "group", anchor: [0.5, 0.5], rect: [s.x * 0.5, 0.06 + s.y * 0.25, 0.65, 0.585], children: panel }]
        };
    }
    return #{ replace_home: true, state: s, refresh_hz: 0,
        behind: [#{ kind: "rect", rect: [0, 0, ctx.width, ctx.height], color: "#0E1827", end_color: "#090F19", vertical: true }],
        nodes: [#{ kind: "group", anchor: [0.5, 0.5], rect: [0, 0, 1.76, 0.725], children: [
            #{ kind: "group", rect: [0, 0, 1.055, 0.725], children: left },
            label("ORBIT   /   06", 1.12, 0.012, 0.35, 0.36, accent),
            #{ kind: "button", id: "settings", open: "settings", text: "设置", rect: [1.55, 0.007, 0.21, 0.08],
               color: "#192536", fg: "#DEE7F5", size: 0.41, radius: 0.04 },
            #{ kind: "group", rect: [1.11 + s.x, 0.14 + s.y, 0.65, 0.585], children: panel }
        ]}]
    };
}
