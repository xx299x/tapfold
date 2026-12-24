use super::{Button, Controls, DeviceLayer, MOUSE, PAD};
use cpui::Ui;

impl Controls {
    pub fn layer_keys(&self, mouse: bool) -> Vec<Button> {
        let keys = if mouse { MOUSE } else { PAD };
        keys.iter()
            .map(|&(key, _)| key)
            .filter(|key| {
                self.layers.contains_key(key)
                    || self.bindings.iter().any(|b| b.prefix == Some(*key))
            })
            .collect()
    }
    pub(super) fn remove_layer(&mut self, trigger: Button) {
        self.layers.remove(&trigger);
        self.bindings.retain(|b| b.prefix != Some(trigger));
    }
    pub(super) fn put_layer(&mut self, old: Option<Button>, trigger: Button, name: String) {
        let mut layer = old
            .and_then(|key| self.layers.remove(&key))
            .unwrap_or(DeviceLayer {
                name: String::new(),
                sticks: None,
            });
        layer.name = name;
        if old.is_some() {
            for binding in &mut self.bindings {
                if binding.prefix == old {
                    binding.prefix = Some(trigger);
                }
            }
        }
        self.layers.insert(trigger, layer);
    }
}

struct Form {
    old: Option<Button>,
    trigger: Button,
    name: String,
    deleting: bool,
}
#[derive(Default)]
pub(super) struct Layers {
    pub prefix: Option<Button>,
    form: Option<Form>,
}

impl Layers {
    pub fn sidebar(&mut self, ui: &mut Ui<'_>, c: &mut Controls, selected: &mut Button) {
        use crate::sidebar::{self, Action, Entry, Options};
        let mouse = selected.mouse();
        let all = if mouse { MOUSE } else { PAD };
        let triggers = c.layer_keys(mouse);
        if self.prefix.is_some_and(|key| !triggers.contains(&key)) {
            self.prefix = None;
            self.form = None;
        }
        let mut entries = vec![Entry {
            id: None,
            name: "基础层".into(),
            trigger: String::new(),
            nested: false,
        }];
        entries.extend(triggers.iter().map(|&key| {
            Entry {
                id: Some(key),
                name: c
                    .layers
                    .get(&key)
                    .map_or("组合层", |l| l.name.as_str())
                    .to_owned(),
                trigger: key.name().into(),
                nested: false,
            }
        }));
        let options = Options {
            edit: self.prefix.is_some(),
            starter: !mouse && c.count(false) == 0 && triggers.is_empty(),
            full: triggers.len() == all.len(),
            ..Default::default()
        };
        match sidebar::show(ui, &entries, self.prefix, options) {
            Some(Action::Select(key)) => {
                self.prefix = key;
                self.form = None;
            }
            Some(Action::Edit) => {
                if let Some(key) = self.prefix {
                    self.form = Some(Form {
                        old: Some(key),
                        trigger: key,
                        name: c
                            .layers
                            .get(&key)
                            .map_or("组合层".into(), |l| l.name.clone()),
                        deleting: false,
                    });
                }
            }
            Some(Action::Starter) => {
                c.starter();
                self.form = None;
            }
            Some(Action::Add) => {
                let trigger = std::iter::once(*selected)
                    .chain(all.iter().map(|&(k, _)| k))
                    .find(|k| !triggers.contains(k))
                    .unwrap_or(*selected);
                self.form = Some(Form {
                    old: None,
                    trigger,
                    name: String::new(),
                    deleting: false,
                });
            }
            _ => {}
        }
        if self.prefix == Some(*selected) {
            *selected = all.iter().find(|(k, _)| k != selected).unwrap().0;
        }
    }
    pub fn form(&mut self, ui: &mut Ui<'_>, c: &mut Controls, mouse: bool) -> bool {
        let all = if mouse { MOUSE } else { PAD };
        let triggers = c.layer_keys(mouse);
        let Some(mut form) = self.form.take() else {
            return false;
        };
        let mut keep = true;
        ui.card().w_fill().gap(16).p(20).children(|ui|{
            ui.heading(if form.old.is_some(){"编辑按住层"}else{"新增按住层"});
            let keys:Vec<_>=all.iter().copied().filter(|(k,_)|Some(*k)==form.old||!triggers.contains(k)).collect();
            ui.row().w_fill().items_center().gap(10).children(|ui|{
                ui.text("层名");ui.text_input(&mut form.name).placeholder("例如  浏览器导航").w_fill();
                ui.text("按住");ui.select(&mut form.trigger,&keys).w(132);
            });
            let conflict=form.old!=Some(form.trigger)&&form.old.is_some()&&c.bindings.iter().any(|b|b.prefix==form.old&&b.button==form.trigger);
            let held=c.bindings.iter().any(|b|b.button==form.trigger&&b.prefix.is_none()&&!b.tap&&b.output!="Fine");
            let valid=!form.name.trim().is_empty()&&form.name.chars().count()<=24&&!form.name.chars().any(char::is_control)&&!conflict&&!held;
            ui.text(if form.deleting{"确认移除这一层的全部动作？保存前可撤销。"}
                else if conflict{"这一层已有该按键的映射，请先清除或更换触发键。"}
                else if held{"此键已有持续按住动作。请先在基础层改为点按，或换一个触发键。"}
                else{"按住触发键进入此层，松开返回基础层。未单独设置的按键沿用基础层。层名最多 24 个字符。"}).w_fill().muted();
            ui.row().w_fill().items_center().gap(10).children(|ui|{
                if let Some(old)=form.old && ui.button(if form.deleting{"确认删除"}else{"删除此层"}).danger().clicked(){
                    if form.deleting{c.remove_layer(old);self.prefix=None;keep=false;}else{form.deleting=true;}
                }
                ui.spacer();
                if ui.button("取消").ghost().clicked(){keep=false;}
                if !form.deleting&&ui.button(if form.old.is_none(){"创建键层"}else{"完成"}).primary().disabled(!valid).clicked(){
                    c.put_layer(form.old,form.trigger,form.name.trim().into());
                    self.prefix=Some(form.trigger);
                    keep=false;
                }
            });
        });
        if keep {
            self.form = Some(form);
        } else {
            ui.request_repaint();
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::{Binding, Button::*};
    #[test]
    fn legacy_combos_and_named_layers_can_coexist() {
        let mut c = Controls::default();
        c.starter();
        assert_eq!(c.layer_keys(false), [RB]);
        c.put_layer(None, Side, "浏览器".into());
        c.bindings.push(Binding {
            prefix: Some(Side),
            button: Middle,
            tap: true,
            output: "Ctrl+T".into(),
        });
        c.put_layer(Some(Side), Extra, "标签页".into());
        c.validate().unwrap();
        assert_eq!(c.bindings.last().unwrap().prefix, Some(Extra));
        let mut copy: Controls = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(copy, c);
        copy.remove_layer(Extra);
        assert!(copy.layer_keys(true).is_empty());
        assert_eq!(copy.layer_keys(false), [RB]);
        assert_eq!(copy.count(true), 0);
    }
}
