// The features: held in place, and the page's scrolling goes from one to the next. The one shown
// plays, and has a button to stop it.
import { glow } from './glow.js';

const calm = matchMedia('(prefers-reduced-motion: reduce)');
const section = document.querySelector('#features'), stage = section.querySelector('.stage');
const shown = [...section.querySelectorAll('article')].map(article => ({
  article, video: article.querySelector('video'), button: article.querySelector('figure button'),
}));

section.classList.add('held');
section.style.setProperty('--count', shown.length);

// Each is there for as much scrolling as any other, from when the section fills the window.
const step = () => (section.offsetHeight - stage.offsetHeight) / shown.length;
const start = i => section.offsetTop + i * step() + (i && 2);
const go = i => scrollTo({ top: i < shown.length ? start(i) : document.querySelector('#start').offsetTop });

// Under each, the way to the next, filling as it comes nearer.
shown.forEach((it, i) => {
  it.next = document.createElement('button');
  it.next.className = 'button next';
  it.next.innerHTML = `<span>${i + 1 < shown.length ? 'Next' : 'Get started'}</span><svg aria-hidden="true"><use href="#icon-arrow-right"/></svg>`;
  it.next.onclick = () => go(i + 1);
  it.article.firstElementChild.append(it.next);
});

// A mark for each, to see how far along it is and to go to one.
const steps = document.createElement('div');
steps.className = 'steps';
const marks = shown.map(({ article }, i) => {
  const mark = document.createElement('button');
  mark.setAttribute('aria-label', article.querySelector('h3').textContent);
  mark.onclick = () => go(i);
  steps.append(mark);
  return mark;
});
stage.append(steps);

const light = glow(stage);

let on = -1;
function look() {
  // (Out of the way while the page skips it: page.js.)
  if (section.hidden) return;
  const { top, bottom } = section.getBoundingClientRect();
  const along = -top / step();
  const now = Math.max(0, Math.min(shown.length - 1, Math.floor(along)));
  if (now !== on) {
    on = now;
    shown.forEach(({ article, video }, i) => {
      article.classList.toggle('on', i === on);
      marks[i].toggleAttribute('aria-current', i === on);
      if (i === on) video.currentTime = 0;
    });
  }
  // (It comes and goes with the section, and is all there while that is held.)
  light(on, Math.max(0, Math.min(1, 1 - top / innerHeight, bottom / innerHeight)));
  shown[on].next.style.setProperty('--along', Math.max(0, Math.min(1, along - on)));
  const seen = top < innerHeight * .5 && bottom > innerHeight * .5;
  // (The one after it is fetched meanwhile.)
  if (seen && shown[on + 1]) shown[on + 1].video.preload = 'auto';
  shown.forEach(({ video }, i) => {
    if (i !== on || !seen) video.pause();
    else if (!video.stopped && video.paused) video.play().catch(() => {});
  });
}

for (const { video, button } of shown) {
  const icon = button.querySelector('use');
  // (Nothing moves by itself for whoever asked for that.)
  video.stopped = calm.matches;
  const show = () => {
    icon.setAttribute('href', video.paused ? '#icon-play' : '#icon-pause');
    button.setAttribute('aria-label', video.paused ? 'Play the video' : 'Pause the video');
  };
  video.onplay = video.onpause = show;
  button.onclick = () => {
    video.stopped = !video.paused;
    if (video.paused) video.play();
    else video.pause();
    show();
  };
  show();
}
look();
addEventListener('scroll', look, { passive: true });
addEventListener('resize', look);
