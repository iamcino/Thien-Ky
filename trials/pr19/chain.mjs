say('script');
const sleep = (ms) => new Promise((later) => setTimeout(later, ms));
const go = (part, n) => { location.href = `chain.html?way=${encodeURIComponent(q.get('way'))}&n=${n}&part=${part}`; };
const n = Number(q.get('n')), way = q.get('way');
if (q.get('part') === 'game') {
  await import('./leave-page.mjs'); await window.open_as(way); say('opened');
  await sleep(Math.random() * 600); go('next', n);
} else {
  const name = way.startsWith('raw') ? 'raw' : 'thien-ky-local-host-writer-v1';
  await navigator.locks.request(name, {ifAvailable: true}, async (lock) => say(lock ? 'lock free' : 'lock held'));
  await sleep(300); say('alive'); await sleep(200); go('game', n + 1);
}
