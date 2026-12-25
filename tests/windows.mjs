// Exercise the shipped GNOME bridge without touching the running desktop.
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';

const source = readFileSync(new URL('../packaging/gnome/extension.js', import.meta.url), 'utf8')
    .replace(/^import .*$/gm, '').replace('export default class', 'class');

function fixture() {
    const desktop = 'notes.desktop';
    const win = seq => ({
        get_stable_sequence: () => seq, get_title: () => 'private title ' + seq,
        is_override_redirect: () => false, get_gtk_application_id: () => null,
        get_wm_class: () => 'notes', get_wm_class_instance: () => null,
        unminimize() { this.minimized = false; },
        can_minimize: () => true,
        minimize() {this.minimized = true; state.active = null;},
    });
    const state = {windows: [win(1), win(2)], active: null, now: 0, status: 'running'};
    const app = {get_windows: () => state.windows, get_state: () => state.status, get_id: () => desktop};
    const context = {
        Main: {sessionMode: state, activateWindow: w => state.active = w},
        global: {
            display: {get_focus_window: () => state.active, get_tab_list: () => state.windows},
            get_current_time: () => state.now, get_window_actors: () => [],
        },
        GLib: {get_monotonic_time: () => state.now, USEC_PER_SEC: 1000000},
        Meta: {TabList: {}}, Extension: class {},
        Shell: {
            AppSystem: {get_default: () => ({lookup_app: id => id === desktop ? app : null})},
            WindowTracker: {get_default: () => ({get_window_app: w => state.windows.includes(w) ? app : null})},
            AppState: {STARTING: 'starting', RUNNING: 'running'},
        },
    };
    const bridge = runInNewContext(source + '\nnew Tapfold()', context);
    bridge.session = 'abc';
    bridge.pending = new Map();
    return {state, bridge, desktop, win};
}

test('capture reads only the foreground window, recall restores that exact window', () => {
    const {state, bridge, desktop} = fixture();
    const [first, second] = state.windows;
    state.active = second;
    assert.equal(JSON.parse(bridge.Windows(false))[0].title, 'private title 1');
    const picked = JSON.parse(bridge.Windows(true));
    assert.deepEqual(picked, [{desktop, id:'abc:2', title:''}]);
    state.active = first;
    second.minimized = true;
    second.get_title = () => 'changed';
    assert.equal(bridge.Focus(desktop, picked[0].id), 'focused');
    assert.equal(state.active, second);
    assert.equal(second.minimized, false);
    assert.equal(bridge.Focus(desktop, picked[0].id), 'focused');
    assert.equal(state.active, second);
    state.windows.pop();
    assert.equal(bridge.Focus(desktop, picked[0].id), 'focused');
    assert.equal(state.active, first);
});

test('no target, lock, uncertain states and launch races', () => {
    const {state, bridge, desktop} = fixture();
    assert.equal(bridge.Windows(true), '[]');
    state.isLocked = true;
    assert.equal(bridge.Windows(true), 'locked');
    assert.equal(bridge.Windows(false), 'locked');
    assert.equal(bridge.Focus(desktop,'abc:1'), 'locked');
    state.isLocked = false;
    state.windows.length = 0;
    assert.equal(bridge.Focus(desktop,'abc:1'), 'unmatched');
    state.status = 'starting';
    assert.equal(bridge.Focus(desktop,'abc:1'), 'pending');
    state.status = 'stopped';
    assert.equal(bridge.Focus(desktop,'abc:1'), 'launch');
    for (let i=0; i<15; i++) assert.equal(bridge.Focus(desktop,'abc:2'), 'pending');
    assert.equal(bridge.Request(desktop,'','','focus'), 'pending');
});

test('game checks only use foreground fullscreen identifiers and respect lock', () => {
    const {state, bridge, desktop} = fixture();
    state.active = state.windows[0];
    state.active.get_title = () => { throw Error('must not read title'); };
    state.active.is_fullscreen = () => false;
    assert.equal(bridge.Fullscreen(), '[]');
    state.active.is_fullscreen = () => true;
    assert.deepEqual(JSON.parse(bridge.Fullscreen()), ['notes', '', '', desktop]);
    state.active.minimized = true;
    assert.equal(bridge.Fullscreen(), '[]');
    state.isLocked = true;
    assert.equal(bridge.Fullscreen(), 'locked');
});

test('cycle raises by recency and includes minimized windows without bouncing between two', () => {
    const {state,bridge,desktop,win}=fixture();
    state.windows=[win(23),win(71),win(12)];
    state.windows[2].minimized=true;
    for (const seq of [23,12,71,23]) {
        assert.equal(bridge.Request(desktop,'','','cycle'),'focused');
        assert.equal(state.active.get_stable_sequence(),seq);
        assert.ok(!state.active.minimized);
        state.windows=[state.active,...state.windows.filter(w=>w!==state.active)];
    }
    state.windows=[state.active];
    assert.equal(bridge.Request(desktop,'','','cycle'),'focused');
    assert.ok(!state.active.minimized);
});

test('toggle, focus and title filtering never launch extra windows',()=>{
    const {state,bridge,desktop}=fixture();
    const [first,second]=state.windows;
    state.active=second;
    assert.equal(bridge.Request(desktop,'','','focus'),'focused');
    assert.equal(state.active,second);
    assert.equal(bridge.Request(desktop,'','not present','cycle'),'unmatched');
    assert.equal(bridge.Request(desktop,'','title 1','cycle'),'focused');
    assert.equal(state.active,first);
    assert.equal(bridge.Request(desktop,'','','toggle'),'minimized');
    assert.equal(first.minimized,true);
    assert.equal(bridge.Request(desktop,'','','toggle'),'focused');
    assert.equal(state.active,first);
    assert.equal(first.minimized,false);
});
