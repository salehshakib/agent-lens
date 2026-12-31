// @ts-check
const root = /** @type {HTMLElement} */ (document.querySelector('main'));
/** @type {{ name: string, at?: number, error?: string, missing?: boolean, account?: string, limits?: { label: string, usedPercent: number, resetsAt?: number }[] }[]} */
let sources = [];

/** @param {number} at */
function clock(at) {
  const date = new Date(at);
  const time = date.toLocaleTimeString('en-US', { hour: 'numeric', minute: '2-digit', hour12: true });
  if (date.toDateString() === new Date().toDateString()) return time;
  return date.toLocaleDateString('en-US', { weekday: 'short', month: 'short', day: 'numeric' }) + ', ' + time;
}

/** @param {number} ms */
function duration(ms) {
  const minutes = Math.max(1, Math.round(ms / 60_000));
  const days = Math.floor(minutes / 1440);
  const hours = Math.floor(minutes / 60) % 24;
  if (days) return `${days}d ${hours}h`;
  return hours ? `${hours}h ${minutes % 60}m` : `${minutes}m`;
}

/** @param {number | undefined} at */
function resetText(at) {
  if (!at) return 'Not started';
  const left = at - Date.now();
  return left > 0 ? `Resets ${clock(at)} (in ${duration(left)})` : `Reset at ${clock(at)}`;
}

/** @param {string} tag @param {string} cls @param {...(Node | string)} children */
function el(tag, cls, ...children) {
  const node = document.createElement(tag);
  node.className = cls;
  node.append(...children);
  return node;
}

function draw() {
  root.replaceChildren(...sources.map(source => {
    const section = el('section', '', el('h2', '', source.name));
    if (source.account) section.append(el('p', 'note account', source.account));
    for (const { label, usedPercent, resetsAt } of source.limits ?? []) {
      const bar = document.createElement('progress');
      bar.max = 100;
      bar.value = usedPercent;
      bar.className = usedPercent >= 90 ? 'critical' : usedPercent >= 75 ? 'high' : '';
      bar.setAttribute('aria-label', `${source.name} ${label} limit used`);
      section.append(el('div', 'limit',
        el('div', 'row', el('span', '', label), el('span', 'percent', `${usedPercent}% used`)),
        bar, el('div', 'note', resetText(resetsAt))));
    }
    if (source.error) section.append(el('p', source.missing ? 'note' : 'error', source.error));
    if (source.at) section.append(el('p', 'note', `${source.error ? 'Last updated' : 'Updated'} ${clock(source.at)}`));
    else if (!source.error) section.append(el('p', 'note', 'Checking limits…'));
    return section;
  }));
}

window.addEventListener('message', event => { sources = event.data; draw(); });
setInterval(draw, 30_000);
// @ts-ignore: provided by VS Code
acquireVsCodeApi().postMessage('ready');
