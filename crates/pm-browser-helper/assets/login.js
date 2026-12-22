/**
 * The script that watches the login forms of a page, in a scripting world the page cannot see. The helper injects it into
 * every page of the web that is kept on disk; it acts only in the top frame. It tells the helper through `__pmLogin`, a
 * function that world is given and the page is not, when the reader sends a form with a password, when a field of a login
 * form takes the keyboard (with where the field is) and when it is left; and it fills the form when the helper calls
 * `__pmLoginFill` with a login the reader picked.
 */
(() => {
  if (window.__pmLoginWatching) return;
  if (window.top !== window || !/^https?:$/.test(location.protocol)) return;
  window.__pmLoginWatching = true;

  /** The input types a user name is typed in. */
  const NAME_TYPES = new Set(['text', 'email', 'tel', '']);

  /**
   * Tells the helper something, with the origin of the page.
   * @param {object} message What to tell, with its `kind`.
   * @returns {void}
   */
  const tell = (message) => {
    try {
      window.__pmLogin(JSON.stringify(Object.assign({ origin: location.origin }, message)));
    } catch (_) { }
  };

  /**
   * Whether an element is a field the reader can see and type in.
   * @param {Element | null} element The element.
   * @returns {boolean} Whether it is an input that is shown, enabled and not read-only.
   */
  const usable = (element) => {
    if (!(element instanceof HTMLInputElement) || element.disabled || element.readOnly) return false;
    const box = element.getBoundingClientRect();
    return box.width > 0 && box.height > 0;
  };

  /**
   * The fields of the login form around an element: its form, or the whole document when it is in none.
   * @param {Element} around An element of the form.
   * @returns {{ username: HTMLInputElement | null, password: HTMLInputElement | null }} The field for the user name, when there is one, and the first password field.
   */
  const loginFields = (around) => {
    const scope = (around instanceof HTMLInputElement && around.form) || around.closest('form') || document;
    const inputs = Array.from(scope.querySelectorAll('input')).filter(usable);
    const password = inputs.find((input) => input.type === 'password') || null;
    if (!password) return { username: null, password: null };
    const named = inputs.find((input) => /\b(username|email)\b/.test(input.autocomplete));
    const before = inputs.slice(0, inputs.indexOf(password)).filter((input) => NAME_TYPES.has(input.type));
    return { username: named || before[before.length - 1] || null, password };
  };

  /**
   * Tells the helper the reader sent the login of the form around an element, when it holds a password.
   * @param {Element} around An element of the form.
   * @returns {void}
   */
  const sent = (around) => {
    const { username, password } = loginFields(around);
    if (!password || !password.value) return;
    tell({ kind: 'sent', username: username ? username.value : '', password: password.value });
  };

  /**
   * Whether an element is a field of a login form.
   * @param {EventTarget | null} element The element.
   * @returns {boolean} Whether it is the password or the user name of a form with a password.
   */
  const loginField = (element) => {
    if (!usable(element instanceof Element ? element : null)) return false;
    if (element.type === 'password') return true;
    return loginFields(element).username === element;
  };

  /**
   * Tells the helper a field of a login form holds the keyboard, and where it is in the page's viewport.
   * @param {HTMLInputElement} field The field.
   * @returns {void}
   */
  const focused = (field) => {
    const box = field.getBoundingClientRect();
    tell({ kind: 'focus', x: box.left, y: box.top, width: box.width, height: box.height });
  };

  /**
   * Sets the value of a field as typing would, so the page's own handlers see the change.
   * @param {HTMLInputElement} field The field.
   * @param {string} value What it holds.
   * @returns {void}
   */
  const setValue = (field, value) => {
    field.value = value;
    field.dispatchEvent(new Event('input', { bubbles: true }));
    field.dispatchEvent(new Event('change', { bubbles: true }));
  };

  /**
   * Fills the login form that holds the keyboard, or the first one of the page, with a login, when the page is still on
   * the origin it was picked for.
   * @param {string} origin The origin the login is for.
   * @param {string} username The user name.
   * @param {string} password The password.
   * @returns {void}
   */
  window.__pmLoginFill = (origin, username, password) => {
    if (location.origin !== origin) return;
    const active = document.activeElement;
    const around = active && active !== document.body ? active : document.querySelector('input[type=password]');
    if (!around) return;
    const fields = loginFields(around);
    if (!fields.password) return;
    if (fields.username && username) setValue(fields.username, String(username));
    setValue(fields.password, String(password == null ? '' : password));
  };

  /** Whether the helper was told a login field holds the keyboard. */
  let told = false;

  /**
   * Tells the helper the login field left the keyboard, when it was told it had it.
   * @returns {void}
   */
  const leave = () => {
    if (!told) return;
    told = false;
    tell({ kind: 'left' });
  };

  window.addEventListener('submit', (event) => {
    if (event.target instanceof Element) sent(event.target);
  }, true);
  window.addEventListener('keydown', (event) => {
    if (event.key === 'Enter' && event.target instanceof HTMLInputElement && loginField(event.target)) sent(event.target);
  }, true);
  window.addEventListener('click', (event) => {
    const button = event.target instanceof Element ? event.target.closest('button, input[type=submit], input[type=button], [role=button]') : null;
    if (button) sent(button);
  }, true);
  window.addEventListener('focusin', (event) => {
    if (loginField(event.target)) {
      const field = event.target;
      told = true;
      requestAnimationFrame(() => {
        if (told && document.activeElement === field) focused(field);
      });
    } else {
      leave();
    }
  }, true);
  window.addEventListener('focusout', () => {
    setTimeout(() => {
      if (!told || !document.hasFocus() || loginField(document.activeElement)) return;
      leave();
    }, 0);
  }, true);
  window.addEventListener('scroll', leave, true);
})();
