//! The page of both windows is the one of the Windows version, ui/panel.html, with the few words and lines changed that are
//! different on a Mac. A test makes sure that every one of them is still there after an update.

const PAGE: &str = include_str!("../../ui/panel.html");

const CHANGES: [(&str, &str); 26] = [
    // words
    ("look:['Windows','Light','Dark']", "look:['System','Light','Dark']"),
    ("Ctrl + Alt + G", "⌃ ⌥ G"),
    ("Ctrl + Alt + Plus or Minus", "⌃ ⌥ + or ⌃ ⌥ −"),
    ("Ctrl + Alt + F", "⌃ ⌥ F"),
    ("Ctrl + Alt + M", "⌃ ⌥ M"),
    ("Start with Windows", "Open at login"),
    ("'Muted in Windows or in a call'", "'Muted on your Mac or in a call'"),
    ("Onest,\"Segoe UI\",sans-serif", "Onest,-apple-system,sans-serif"),
    // updates: a button that looks for one now, and the way by hand when one did not work, see install.rs
    (
        "<label class=\"row\"><span>Look for updates<small id=\"version\"></small></span>",
        "<div class=\"row\"><span>Updates<small id=\"version\" role=\"status\"></small></span><button class=\"pill quiet\" id=\"look\">Check now</button></div><label class=\"row\"><span>Look for updates by itself<small>Once a day, and when you open Glide</small></span>",
    ),
    ("say('version','You have '+st.version)", "say('version',known||'You have '+st.version)"),
    (
        "const news=v=>v==='failed'?tell('The update did not work','Try again'):tell('Glide '+v+' is ready','Update');",
        "let known='',pressed=0;\nconst news=v=>{const own=pressed;pressed=0;if($('look'))$('look').disabled=false;if(v==='none')known=own?'You have '+st.version+', the newest':'';else if(v==='offline')known=own?'GitHub did not answer. Try again later':'';else if(v==='failed')tell('The update did not work','Download it');else{known='You have '+st.version+', and '+v+' is ready';tell('Glide '+v+' is ready','Update')}sync()};\nif($('look'))$('look').onclick=()=>{pressed=1;known='Looking…';$('look').disabled=true;sync();send('check')};",
    ),
    (
        "b.onclick=()=>{tell('Updating. Glide restarts by itself.','');send('update')}",
        "b.onclick=()=>{if(b.textContent==='Update'){tell('Updating. Glide restarts by itself.','');if($('look'))$('look').disabled=true}send('update')}",
    ),
    // macOS draws the buttons, the frame and the corners of the window
    ("<button class=\"icon\" data-send=\"win min\" aria-label=\"Minimise\">", "<button class=\"icon\" hidden>"),
    ("<button class=\"icon\" data-send=\"win max\" aria-label=\"Maximise\">", "<button class=\"icon\" hidden>"),
    ("<button class=\"icon\" data-send=\"win close\" aria-label=\"Close\">", "<button class=\"icon\" hidden>"),
    ("const side=e=>(e.clientY<6", "const side=e=>1?'':(e.clientY<6"),
    // the colour picker of macOS behind the name that Chrome has for its own
    (
        "'use strict';",
        "'use strict';\nwindow.EyeDropper=class{open(){return new Promise((ok,no)=>{window.dropped=c=>c?ok({sRGBHex:c}):no();window.ipc?.postMessage('drop')})}};",
    ),
    // reading the mute buttons of other apps needs a permission here
    (
        "aria-label=\"Mic\"></div></div>",
        "aria-label=\"Mic\"></div></div><div class=\"row\" id=\"accessRow\" hidden><span>Mute buttons of call apps<small>macOS asks for Accessibility first. Without it only your Mac’s own mute counts</small></span><button class=\"pill quiet\" data-send=\"access\">Allow</button></div>",
    ),
    ("say('minutes',st.focus+' min')", "say('minutes',st.focus+' min');$('accessRow').hidden=!st.mic||!!st.access"),
    // the small panel: solid, so that it reads well over anything. It hangs from the menu bar and opens as quickly as a menu
    (
        "<img class=\"behind\" alt=\"\"><div class=\"mid\"><img class=\"behind\" alt=\"\"></div><div class=\"rim\"></div>",
        "<div class=\"rim\"></div>",
    ),
    ("P.classList.remove('gone')));", "P.classList.remove('gone')));new ResizeObserver(()=>send('tall '+P.offsetHeight)).observe(P);"),
    (
        ".panel{position:fixed;right:14px;bottom:14px;width:364px;border-radius:32px;overflow:hidden;box-shadow:0 6px 14px var(--far);transform-origin:80% 100%;transition:transform .6s var(--spring),opacity .16s,visibility 0s;will-change:transform}",
        ".panel{position:fixed;left:14px;top:6px;width:364px;border-radius:26px;overflow:hidden;box-shadow:0 8px 16px -4px var(--far);background:var(--bg)}",
    ),
    (
        ".panel.gone{transform:translateY(40px) scale(.8);opacity:0;visibility:hidden;transition:transform .2s ease-in,opacity .18s,visibility 0s .2s}",
        ".panel.gone{}",
    ),
    (
        "inset 0 0 0 1px var(--rim),inset 2px 2px 1px -1px #fff,inset -2px -2px 1px -1px #ffffffa6,inset 0 0 12px #ffffff38",
        "inset 0 0 0 1px var(--line),inset 0 1px 0 var(--rim)",
    ),
    // pressing something has to feel the same everywhere
    (
        ".tile:active{transform:scale(.96)}",
        ".tile,.pill,.icon,.step button{transition:transform .14s var(--ease)}.tile:active{transform:scale(.97)}",
    ),
    // room for the three buttons of macOS
    (
        "/* the app itself */",
        "/* the app itself */\n#grab{padding-left:96px}.new .pill,#look{white-space:nowrap}#look:disabled{opacity:.5}",
    ),
];

/// The page in the right colours from the first moment on.
pub fn html(dark: bool) -> String {
    let mut page = PAGE.to_string();
    for (from, to) in CHANGES {
        page = page.replacen(from, to, 1);
    }
    if !dark {
        page = page.replacen("data-theme=\"dark\"", "data-theme=\"light\"", 1);
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_that_changes_for_the_mac_is_there_once() {
        for (from, _) in CHANGES {
            assert_eq!(PAGE.matches(from).count(), 1, "{from}");
        }
        let page = html(false);
        for word in ["Windows", "Ctrl", "Segoe"] {
            assert!(!page.contains(word), "{word}: {:?}", page.split_once(word).map(|p| p.0.chars().rev().take(60).collect::<String>()));
        }
    }

    /// For a look in a browser: cargo test --bin GlidePanel the_page -- --ignored   writes target/page/
    #[test]
    #[ignore = "writes files"]
    fn the_page_to_look_at() {
        let at = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/page");
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join("window.html"), html(true)).unwrap();
        for name in ["/Onest.ttf", "/icon.png", "/big-glass.png", "/big-metal.png", "/big-ink.png", "/big-clay.png", "/big-contrast.svg"] {
            std::fs::write(at.join(&name[1..]), crate::file(name).unwrap().1).unwrap();
        }
    }
}
