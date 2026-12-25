'use strict';

const groups = {
  edit: {trigger: '按住空格', hint: '轻按仍然输入空格', bindings: [['E / S / D / F','↑ / ← / ↓ / →'],['A / G','上一个词 / 下一个词'],['P / ;','行首 / 行尾'],['C / V','复制 / 粘贴'],['X / Z','剪切 / 撤销'],['N / H','保存 / 查找'],['Q / Y','全选 / 重做'],[', / .','向上 / 向下翻页']]},
  select: {trigger: '先按住空格，再按 Shift', hint: '松开 Shift 回到空格层', bindings: [['E / S / D / F','上下左右选择'],['A / G','按词选择'],['P / ;','选至行首 / 行尾'],[', / .','向上 / 向下选一页']]},
  browser: {trigger: '先按住 Caps Lock，再按 Shift', hint: '面向浏览器常用快捷键', bindings: [['T / R','新建 / 恢复标签'],['H / L','上一个 / 下一个标签'],['D / F','地址栏 / 页内查找'],['A / G','后退 / 前进'],['E / B','刷新 / 收藏网页'],['J / U','缩小 / 放大'],['K','恢复默认缩放'],['W','关闭当前标签']]},
  develop: {trigger: '先按住 Caps Lock，再按 Alt', hint: '以 VS Code 默认键位为例', bindings: [['P','命令面板'],['F','快速打开文件'],['S','全局搜索'],['B','切换侧栏'],['J','切换面板'],['K','切换终端'],['E','资源管理器'],['G','源代码管理']]},
  window: {trigger: '按住 Caps Lock / 反引号', hint: '系统与桌面环境可能影响窗口动作', bindings: [['Caps + S / F','左 / 右分屏'],['Caps + E / D','最大化 / 还原'],['Caps + W','切换窗口'],['Space + F1','收藏前台窗口'],['` + I / J / K / L','移动指针'],['` + U / O','鼠标左键 / 右键'],['` + P / ;','向上 / 向下滚动'],['` + H / N','上一个 / 下一个标签']]}
};

const groupTabs = [...document.querySelectorAll('[data-group]')];
function selectGroup(id, focus = false) {
  const data = groups[id];
  if (!data) return;
  groupTabs.forEach(tab => {
    const selected = tab.dataset.group === id;
    tab.setAttribute('aria-selected', String(selected));
    tab.tabIndex = selected ? 0 : -1;
    if (selected && focus) tab.focus();
  });
  document.querySelector('#keymap-trigger').textContent = data.trigger;
  document.querySelector('#keymap-hint').textContent = data.hint;
  document.querySelector('#keymap-panel').setAttribute('aria-labelledby', `tab-${id}`);
  document.querySelector('#keymap-bindings').replaceChildren(...data.bindings.map(([key, action]) => {
    const row = document.createElement('div'); row.className = 'binding';
    const kbd = document.createElement('kbd'); kbd.textContent = key;
    const span = document.createElement('span'); span.textContent = action;
    row.append(kbd, span); return row;
  }));
}
groupTabs.forEach((tab, index) => {
  tab.addEventListener('click', () => selectGroup(tab.dataset.group));
  tab.addEventListener('keydown', event => {
    let next;
    if (event.key === 'ArrowDown' || event.key === 'ArrowRight') next = (index + 1) % groupTabs.length;
    if (event.key === 'ArrowUp' || event.key === 'ArrowLeft') next = (index - 1 + groupTabs.length) % groupTabs.length;
    if (event.key === 'Home') next = 0;
    if (event.key === 'End') next = groupTabs.length - 1;
    if (next !== undefined) { event.preventDefault(); selectGroup(groupTabs[next].dataset.group, true); }
  });
});
selectGroup('edit');

const rows = [
  ['Esc','1','2','3','4','5','6','7','8','9','0','⌫'],
  ['Tab','Q','W','E','R','T','Y','U','I','O','P','↵'],
  ['Caps','A','S','D','F','G','H','J','K','L',';','\''],
  ['Shift','Z','X','C','V','B','N','M',',','.','/','Shift'],
  ['Ctrl','Win','Alt','Space','Alt','Win','Ctrl']
];
const mappings = {
  space: {E:'↑', S:'←', D:'↓', F:'→', C:'复制', V:'粘贴', N:'保存', H:'查找', A:'上个词', G:'下个词'},
  caps: {S:'左分屏', F:'右分屏', E:'最大化', D:'还原', W:'切窗口'},
  plain: {}
};
let mode = 'space';
let cursor = 9;
const sentence = '把时间留给思考，把重复交给键盘。';
const feedback = document.querySelector('#demo-feedback');
const modeButtons = [...document.querySelectorAll('[data-mode]')];
function renderText() {
  const start = document.createTextNode(sentence.slice(0, cursor));
  const caret = document.createElement('span'); caret.className = 'caret'; caret.setAttribute('aria-hidden', 'true');
  const end = document.createTextNode(sentence.slice(cursor));
  document.querySelector('#demo-text').replaceChildren(start, caret, end);
}
function setMode(next) {
  mode = next;
  modeButtons.forEach(button => button.setAttribute('aria-pressed', String(button.dataset.mode === mode)));
  document.querySelector('.play-topline>span:last-child').textContent = `${mode === 'space' ? '01' : mode === 'caps' ? '02' : '03'} / 03`;
  document.querySelector('#mode-caption').textContent = mode === 'space' ? '空格按住，S 向左，F 向右。' : mode === 'caps' ? '按住 Caps，管理当前窗口。' : '松开触发键，回到熟悉的输入。';
  feedback.textContent = mode === 'space' ? '点一下 S / F，看看光标怎么走。' : mode === 'caps' ? '点一下 S / F，体验窗口动作提示。' : '这是普通输入层。点击按住空格，展开另一层。';
  document.querySelector('#keyboard').replaceChildren(...rows.map(keys => {
    const row = document.createElement('div'); row.className = 'keyboard-row';
    keys.forEach(key => {
      const button = document.createElement('button'); button.type = 'button'; button.className = 'key';
      if (['Tab','Caps','Shift','Esc','⌫','↵'].includes(key)) button.classList.add('wide');
      if (['Ctrl','Win','Alt'].includes(key)) button.classList.add('mod');
      if (key === 'Space') button.classList.add('space');
      if ((mode === 'space' && key === 'Space') || (mode === 'caps' && key === 'Caps')) button.classList.add('trigger');
      const mapped = mappings[mode][key];
      if (mapped) button.classList.add('mapped');
      const name = document.createElement('span'); name.textContent = key;
      const small = document.createElement('small'); small.textContent = mapped || (key === 'Space' ? '轻按如常 · 长按展开' : '\u00a0');
      button.setAttribute('aria-label', mapped ? `${key}：${mapped}` : key);
      button.dataset.key = key;
      button.append(name, small);
      button.addEventListener('click', () => {
        if (key === 'Space') { setMode(mode === 'space' ? 'plain' : 'space'); return; }
        if (key === 'Caps') { setMode(mode === 'caps' ? 'plain' : 'caps'); return; }
        perform(key);
      });
      row.append(button);
    }); return row;
  }));
}
function perform(key) {
  if (mode === 'space' && ['S','F','A','G'].includes(key)) {
    cursor = Math.max(0, Math.min(sentence.length, cursor + ({S:-1,F:1,A:-3,G:3}[key])));
    renderText();
  }
  const action = mappings[mode][key];
  feedback.textContent = mode === 'space' && ['E','D'].includes(key) ? `${key} → ${action}（多行编辑器中上下移动）` : action ? `${key} → ${action}${mode === 'caps' ? '（演示，不操作本机窗口）' : ''}` : `${key} → 原键输入（演示）`;
}
modeButtons.forEach(button => button.addEventListener('click', () => setMode(button.dataset.mode)));
document.querySelector('.demo-editor').addEventListener('keydown', event => {
  if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
  const key = event.key.toUpperCase();
  if (Object.hasOwn(mappings[mode], key)) { event.preventDefault(); perform(key); }
});
renderText(); setMode('space');

document.querySelector('#copy-prompt').addEventListener('click', async () => {
  const status = document.querySelector('#copy-status');
  const prompt = document.querySelector('#ai-prompt');
  try {
    await navigator.clipboard.writeText(prompt.textContent.trim());
    status.textContent = '已复制，把【填写常用应用和操作】换成你的需求即可。';
    document.querySelector('#copy-prompt').firstChild.textContent = '已复制 ';
  } catch {
    const selection = window.getSelection();
    const range = document.createRange(); range.selectNodeContents(prompt);
    selection.removeAllRanges(); selection.addRange(range);
    status.textContent = '已选中提示词，请按 Ctrl+C 或长按复制。';
  }
});
