import { t, lang } from '../i18n.js';
import { api } from '../api.js';
import { esc } from '../util.js';
import { createQueue } from '../onlinequeue.js';
import { playerState } from '../player.js';

let root, language, client = '', query = '', mode = 'title', format = 'mp3';
let hits = [], searching = false, message = '', ready;
let gequhaiQuery = '';
const selected = new Set();
const tr = key => esc(t('online.' + key));
try { client = localStorage.getItem('jamendo.client') || ''; } catch (_) {}
const queue = createQueue(j => api.invoke('jamendo_download', { client, id: j.track.id, format: j.format }), drawQueue);

function drawQueue() {
  if (!root) return;
  root.querySelector('.jobs').innerHTML = [...queue.jobs].map(([key, j]) => {
    const progress = j.status === 'downloading' ? (j.total ? Math.floor(100 * j.bytes / j.total) + '%' : (j.bytes / 1048576).toFixed(1) + ' MiB') : '';
    const retry = j.status === 'failed' ? '<button class="btn" data-retry="' + esc(key) + '">' + tr('retry') + '</button>' : '';
    const error = j.status === 'failed' ? esc(t(j.error.startsWith('online.') ? j.error : 'online.network')) : '';
    return `<li><span>${esc(j.track.name)} · ${esc(j.format.toUpperCase())}</span><span>${tr(j.status)} ${progress} ${error}</span>${retry}</li>`;
  }).join('');
}
function drawHits() {
  root.querySelector('.results').innerHTML = hits.map(x => `<li>
    <label><input type="checkbox" data-pick="${esc(x.id)}" ${x.allowed ? '' : 'disabled'} ${selected.has(x.id) ? 'checked' : ''}>
    <span><strong>${esc(x.name)}</strong><small>${esc(x.artist)} · ${esc(x.license)}</small></span></label>
    ${x.preview ? '<button class="btn" data-preview="' + esc(x.id) + '">' + tr('preview') + '</button>' : ''}
    ${x.allowed ? '<button class="btn" data-get="' + esc(x.id) + '">' + tr('download') + '</button>' : tr('streamOnly')}</li>`).join('');
  root.querySelector('[data-batch]').disabled = !selected.size;
  root.querySelector('[data-all]').disabled = !hits.some(x => x.allowed);
  root.querySelector('.message').textContent = message ? t(message) : '';
  root.querySelector('.jamendo [type=submit]').disabled = searching;
}
export function stopPreview() {
  const audio = root?.querySelector('audio');
  if (audio?.hasAttribute('src')) { audio.pause(); audio.removeAttribute('src'); audio.load(); audio.hidden = true; }
}
export function renderOnline(view) {
  if (root && language === lang()) { if (root.parentNode !== view) view.replaceChildren(root); return; }
  stopPreview();
  language = lang();
  root = document.createElement('section');
  root.className = 'online';
  root.innerHTML = `<h1>${tr('title')}</h1>
    <h2>${tr('gequhai')}</h2><p>${tr('gequhaiHint')}</p>
    <form class="gequhai"><label>${tr('gequhaiKeyword')}<input type="search" name="keyword" maxlength="128" required></label>
    <button type="submit" class="btn">${tr('gequhai')}</button>
    <button type="submit" class="btn" name="browser">${tr('gequhaiBrowser')}</button></form>
    <p class="gequhai-status" role="status"></p>
    <h2>Jamendo</h2><p>${tr('privacy')}</p>
    <form class="jamendo"><label>Jamendo Client ID<input name="client" required maxlength="128" autocomplete="off"></label>
    <label>${tr('field')}<select name="mode"><option value="title">${tr('song')}</option><option value="artist">${tr('artist')}</option></select></label>
    <label>${tr('query')}<input name="query" type="search" required maxlength="128"></label>
    <button type="submit" class="btn">${tr('search')}</button></form>
    <p class="message" role="status"></p><audio controls hidden preload="none"></audio>
    <div class="online-actions"><label>${tr('format')} <select name="format"><option value="mp3">MP3</option><option value="flac">FLAC</option></select></label>
    <button class="btn" data-all>${tr('all')}</button><button class="btn" data-batch>${tr('batch')}</button></div>
    <ul class="results"></ul><h2>${tr('queue')}</h2><ul class="jobs"></ul>`;
  const gequhai = root.querySelector('.gequhai');
  const keyword = gequhai.elements.keyword;
  keyword.value = gequhaiQuery;
  keyword.oninput = () => { gequhaiQuery = keyword.value; };
  gequhai.onsubmit = async e => {
    e.preventDefault();
    const status = root.querySelector('.gequhai-status');
    const buttons = gequhai.querySelectorAll('button');
    buttons.forEach(b => { b.disabled = true; });
    status.textContent = '';
    try {
      await api.invoke('gequhai_search', { query: keyword.value.trim(), browser: e.submitter?.name === 'browser', chinese: lang() === 'zh-CN' });
    } catch (_) { status.textContent = t('online.gequhaiError'); }
    finally { buttons.forEach(b => { b.disabled = false; }); }
  };
  const form = root.querySelector('.jamendo');
  form.elements.client.value = client;
  form.elements.mode.value = mode;
  form.elements.query.value = query;
  root.querySelector('[name=format]').value = format;
  form.oninput = () => {
    client = form.elements.client.value.trim(); query = form.elements.query.value; mode = form.elements.mode.value;
    try { localStorage.setItem('jamendo.client', client); } catch (_) {}
  };
  form.onsubmit = async e => {
    e.preventDefault();
    if (searching) return;
    searching = true; hits = []; selected.clear(); message = 'online.searching'; drawHits();
    try {
      hits = await api.invoke('jamendo_search', { client, query, mode });
      message = hits.length ? '' : 'online.empty';
    } catch (error) { message = String(error).startsWith('online.') ? String(error) : 'online.network'; }
    searching = false; drawHits();
  };
  root.onchange = e => {
    if (e.target.name === 'format') format = e.target.value;
    if (e.target.dataset.pick) {
      if (e.target.checked) selected.add(e.target.dataset.pick); else selected.delete(e.target.dataset.pick);
      root.querySelector('[data-batch]').disabled = !selected.size;
    }
  };
  root.onclick = async e => {
    const b = e.target.closest('button');
    if (!b) return;
    const d = b.dataset;
    if ('all' in d) { hits.filter(x => x.allowed).forEach(x => selected.add(x.id)); drawHits(); }
    if ('batch' in d) queue.add(hits.filter(x => selected.has(x.id)), format);
    if (d.get) queue.add(hits.filter(x => x.id === d.get), format);
    if (d.retry) queue.retry(d.retry);
    if (d.preview) {
      const audio = root.querySelector('audio');
      const hit = hits.find(x => x.id === d.preview);
      if (!hit?.preview) return;
      try {
        if (playerState().playing) await api.invoke('player_toggle');
        if (!audio.isConnected) return;
        audio.src = hit.preview; audio.hidden = false; await audio.play();
      } catch (_) { message = 'online.previewError'; drawHits(); }
    }
  };
  if (!ready) ready = Promise.all([
    api.listen('jamendo-progress', p => queue.progress(p)),
    api.listen('player://state', s => { if (s.playing && root?.querySelector('audio[src]')) stopPreview(); }),
  ]).catch(() => { ready = null; });
  view.replaceChildren(root); drawHits(); drawQueue();
}
