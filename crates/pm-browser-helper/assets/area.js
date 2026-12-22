/**
 * The script that runs inside a page, in a scripting world the page cannot see, while the reader
 * drags a rectangle over it: it reports the rectangle through `__pmArea`, in viewport pixels with
 * how far the page is scrolled. It takes its own elements off the page before it reports, so they
 * are not in the picture. Only events the reader made (`isTrusted`) count.
 */
(() => {
  if (window.__pmAreaMode) window.__pmAreaMode.stop();
  const smallest = 4;
  const veil = document.createElement('div');
  veil.style.cssText = 'position:fixed;left:0;top:0;right:0;bottom:0;z-index:2147483647;cursor:crosshair;';
  const box = document.createElement('div');
  box.style.cssText = 'position:fixed;box-sizing:border-box;display:none;pointer-events:none;border:2px solid #4c8bf5;background:rgba(76,139,245,.15);box-shadow:0 0 0 9999px rgba(0,0,0,.35);';
  const hint = document.createElement('div');
  hint.textContent = 'Drag over the area to add. Esc cancels.';
  hint.style.cssText = 'position:fixed;top:8px;left:50%;transform:translateX(-50%);padding:4px 10px;border-radius:6px;font:12px sans-serif;color:#fff;background:#222;pointer-events:none;';
  veil.appendChild(box);
  veil.appendChild(hint);
  document.documentElement.appendChild(veil);
  let start = null;
  const rectOf = (e) => {
    const x = Math.min(start.x, e.clientX);
    const y = Math.min(start.y, e.clientY);
    return { x, y, width: Math.abs(e.clientX - start.x), height: Math.abs(e.clientY - start.y) };
  };
  const swallow = (e) => { e.preventDefault(); e.stopPropagation(); e.stopImmediatePropagation(); };
  const down = (e) => {
    swallow(e);
    if (!e.isTrusted || e.button !== 0) return;
    start = { x: e.clientX, y: e.clientY };
    hint.style.display = 'none';
  };
  const move = (e) => {
    swallow(e);
    if (!start) return;
    const r = rectOf(e);
    box.style.display = 'block';
    box.style.left = r.x + 'px';
    box.style.top = r.y + 'px';
    box.style.width = r.width + 'px';
    box.style.height = r.height + 'px';
  };
  const up = (e) => {
    swallow(e);
    if (!e.isTrusted || !start) return;
    const r = rectOf(e);
    start = null;
    box.style.display = 'none';
    if (r.width < smallest || r.height < smallest) { hint.style.display = 'block'; return; }
    stop();
    __pmArea(JSON.stringify({ rect: { x: r.x, y: r.y, width: r.width, height: r.height, scrollX: window.scrollX, scrollY: window.scrollY } }));
  };
  const key = (e) => {
    if (e.isTrusted && e.key === 'Escape') { swallow(e); stop(); __pmArea(JSON.stringify({})); }
  };
  const wheel = (e) => e.preventDefault();
  function stop() {
    document.removeEventListener('keydown', key, true);
    veil.remove();
    delete window.__pmAreaMode;
  }
  veil.addEventListener('mousedown', down, true);
  veil.addEventListener('mousemove', move, true);
  veil.addEventListener('mouseup', up, true);
  veil.addEventListener('wheel', wheel, { passive: false });
  for (const name of ['click', 'contextmenu', 'dblclick', 'auxclick']) veil.addEventListener(name, swallow, true);
  for (const name of ['pointerdown', 'pointerup', 'pointermove']) veil.addEventListener(name, (e) => e.stopPropagation(), true);
  document.addEventListener('keydown', key, true);
  window.__pmAreaMode = { stop };
})();
