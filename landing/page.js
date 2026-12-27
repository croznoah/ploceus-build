import './scenes.js';
import './videos.js';
import './logo.js';

const menu = document.querySelector('#menu');
const links = document.querySelector('#links');

function showMenu(open) {
  menu.setAttribute('aria-expanded', String(open));
  links.classList.toggle('open', open);
}
menu.onclick = () => showMenu(!links.classList.contains('open'));
document.addEventListener('click', event => {
  if (!menu.contains(event.target)) showMenu(false);
});
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && links.classList.contains('open')) {
    showMenu(false);
    menu.focus();
  }
});

// Get started at the top and the ways back up go right there: the features are out of the way until
// they have.
const features = document.querySelector('#features'), start = document.querySelector('#start');
function skip(event) {
  if (event.metaKey || event.ctrlKey || event.shiftKey || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  event.preventDefault();
  if (features.hidden) return;
  const { hash } = event.currentTarget, began = performance.now();
  const y = scrollY, over = features.getBoundingClientRect().top < 0 ? features.offsetHeight : 0;
  features.hidden = true;
  scrollTo({ top: y - over, behavior: 'instant' });
  scrollTo({ top: hash === '#start' ? start.offsetTop : 0, behavior: 'smooth' });
  let last = -1, same = 0;
  requestAnimationFrame(function wait(now) {
    same = scrollY === last ? same + 1 : 0;
    last = scrollY;
    if (same < 8 || now - began < 300) return requestAnimationFrame(wait);
    // (Whoever stopped it on the way stays where they are.)
    const under = start.getBoundingClientRect().top < innerHeight / 2;
    features.hidden = false;
    scrollTo({ top: last + (under ? features.offsetHeight : 0), behavior: 'instant' });
    if (under === (hash === '#start')) history.pushState(null, '', hash);
  });
}
for (const link of document.querySelectorAll('.hero a[href="#start"], footer a[href="#top"]')) link.onclick = skip;

for (const button of document.querySelectorAll('[data-copy]')) {
  const label = button.querySelector('span'), icon = button.querySelector('use'), said = label.textContent;
  let reset;
  button.onclick = async () => {
    const text = document.getElementById(button.dataset.copy);
    try {
      await navigator.clipboard.writeText(text.textContent);
      label.textContent = 'Copied';
      icon.setAttribute('href', '#icon-check');
    } catch {
      // (No clipboard to write to: shown, to copy by hand.)
      text.hidden = false;
      text.scrollIntoView({ block: 'center' });
      getSelection().selectAllChildren(text);
      label.textContent = 'Selected';
    }
    clearTimeout(reset);
    reset = setTimeout(() => {
      label.textContent = said;
      icon.setAttribute('href', '#icon-copy');
    }, 2000);
  };
}
