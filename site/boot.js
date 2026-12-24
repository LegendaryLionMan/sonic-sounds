// The only handwritten JavaScript of the interface. A page cannot load WebAssembly without it.
// 1. Puts the saved theme on the page before the first paint, which happens before the module is ready.
// 2. Loads the interface, written in Rust (crates/web).
(() => {
  const root = document.documentElement;
  root.dataset.theme = 'mixtape85';
  try {
    const saved = JSON.parse(localStorage.getItem('sonic-sounds:theme:v1'));
    if (saved && /^[a-z0-9-]+$/.test(saved.theme)) root.dataset.theme = saved.theme;
  } catch { /* storage is off or damaged: the default theme stays */ }

  const loaded = import('/site/wasm/sonic_web.js');
  const start = () => loaded.then((module) => module.default({ module_or_path: '/site/wasm/sonic_web_bg.wasm' })).catch((error) => {
    console.error(error);
    const note = document.createElement('p');
    note.className = 'boot-error';
    note.setAttribute('role', 'alert');
    note.textContent = 'The interface did not load. Build it with: cargo run -p sonic-tools -- web';
    document.body.prepend(note);
  });
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start);
  else start();
})();
