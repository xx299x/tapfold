'use strict';

const picker = document.querySelector('select');
const theme = document.querySelector('button');
const picture = document.querySelector('#screen');
const full = document.querySelector('#full');

function render() {
  const fragment = location.hash.slice(1);
  const dark = fragment.endsWith('-dark');
  const screen = fragment.replace(/-dark$/, '');
  picker.value = [...picker.options].some(option => option.value === screen) ? screen : 'keyboard';
  const label = picker.selectedOptions[0].text;
  document.body.classList.toggle('preview-dark', dark);
  theme.textContent = dark ? '切换浅色' : '切换深色';
  full.href = picture.src = picker.value + (dark ? '-dark' : '') + '.webp';
  picture.alt = 'Tapfold ' + label + (dark ? '（深色）' : '（浅色）');
  document.title = label + ' · Tapfold 界面预览';
}

picker.addEventListener('change', () => {
  location.hash = picker.value + (document.body.classList.contains('preview-dark') ? '-dark' : '');
});
theme.addEventListener('click', () => {
  location.hash = picker.value + (document.body.classList.contains('preview-dark') ? '' : '-dark');
});
window.addEventListener('hashchange', render);
render();
