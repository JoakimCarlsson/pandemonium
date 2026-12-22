/**
 * The script that runs in the page's own world after an element was picked: it finds the element
 * marked `data-pm-picked`, takes the mark off and gives the component that rendered it and that
 * component's properties, when the page is built with React.
 */
(() => {
  const el = document.querySelector('[data-pm-picked]');
  if (!el) return null;
  el.removeAttribute('data-pm-picked');
  const key = Object.keys(el).find((k) => k.startsWith('__reactFiber$') || k.startsWith('__reactInternalInstance$'));
  let fiber = key ? el[key] : null;
  while (fiber) {
    const type = fiber.type;
    let name = '';
    if (typeof type === 'function') {
      name = type.displayName || type.name || '';
    } else if (type && typeof type === 'object') {
      const inner = type.render || type.type;
      name = type.displayName || (inner && (inner.displayName || inner.name)) || '';
    }
    if (name) {
      const props = [];
      const own = fiber.memoizedProps || {};
      for (const k of Object.keys(own)) {
        if (k === 'children' || k === 'key' || k === 'ref') continue;
        const v = own[k];
        if (typeof v === 'string') props.push([k, JSON.stringify(v)]);
        else if (typeof v === 'number' || typeof v === 'boolean') props.push([k, '{' + v + '}']);
        else if (v === null) props.push([k, '{null}']);
        if (props.length >= 10) break;
      }
      return { name, props };
    }
    fiber = fiber.return;
  }
  return null;
})()
