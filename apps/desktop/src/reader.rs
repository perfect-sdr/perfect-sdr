// SPDX-License-Identifier: MPL-2.0

//! What a screen reader is told, and how the keyboard reaches everything.
//!
//! Almost all of it happens by itself. A text that is given to `child` is one that a screen reader finds, and what has an
//! `on_click` is a button that the Tab key reaches, named after the texts in it. A screen only has to say what cannot be
//! seen from that:
//!
//! - `named` gives a name to a button that only has a picture. A test finds those without one.
//! - `pressed` tells whether something is switched on or chosen.
//! - `silent` shows a text that a screen reader has no use for.
//! - [`behind`] is for what lies below a window or a list that is open. Neither the Tab key nor a screen reader goes there.
//!
//! GPUI passes it on to the screen readers of Windows, macOS and Linux. It builds nothing while none is running.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::panic::Location;
use std::rc::Rc;

use gpui::{
    AccessibleAction, App, Bounds, ClickEvent, Context, Element, ElementId, FocusHandle,
    GlobalElementId, InspectorElementId, KeyDownEvent, LayoutId, Pixels, Role, ScrollHandle,
    ScrollStrategy, SharedString, Toggled, UniformListScrollHandle, Window, WindowId, accesskit,
    canvas, px, rgb,
};

use crate::scroll::bring_into_view;
use crate::station::{Screen, Station};
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::t;

/// Names something that the keyboard can reach, also in the next frame: its id, and how many had the same one before it.
type Key = (ElementId, u32);

/// A line of a long list: the list and its number.
type Row = (&'static str, usize);

/// The controls of a window.
#[derive(Default)]
struct Controls {
    handles: HashMap<Key, (FocusHandle, u64)>,
    fields: HashMap<&'static str, FocusHandle>,
    /// The long lists, which only make the lines in sight, and how many each has.
    lists: HashMap<&'static str, (UniformListScrollHandle, usize)>,
    rows: HashMap<Row, (FocusHandle, u64)>,
    frame: u64,
}

#[derive(Default)]
struct Reader {
    window: Option<WindowId>,
    /// A screen reader is running.
    active: bool,
    behind: bool,
    /// Something in this frame already said that it is the chosen one.
    claimed: bool,
    /// How often each place in the code made a text, and each id a control.
    texts: HashMap<&'static Location<'static>, u32>,
    ids: HashMap<ElementId, u32>,
    focused: Option<FocusHandle>,
    /// The line that is being made.
    row: Option<Row>,
    controls: HashMap<WindowId, Controls>,
    /// Only GPUI can make a handle, and where one is needed it is not at hand.
    spare: Vec<FocusHandle>,
}

thread_local! {
    static READER: RefCell<Reader> = RefCell::default();
    static PLACE: RefCell<Option<Place>> = const { RefCell::new(None) };
}

/// Where the control with the focus is, and what is visible of the list around it.
#[derive(Clone)]
struct Place {
    handle: FocusHandle,
    itself: Bounds<Pixels>,
    around: Bounds<Pixels>,
    done: bool,
}

/// More than any screen has controls that were not there before.
const SPARE: usize = 400;

/// Until a line that was scrolled to is there.
const FRAMES: u8 = 2;

/// Has to come before a window is drawn.
pub fn begin(window: &Window, cx: &App) {
    READER.with_borrow_mut(|r| {
        let id = window.window_handle().window_id();
        r.window = Some(id);
        r.active = window.is_a11y_active();
        (r.behind, r.claimed) = (false, false);
        r.texts.clear();
        r.ids.clear();
        r.focused = window.focused(cx);
        while r.spare.len() < SPARE {
            r.spare.push(cx.focus_handle());
        }
        let controls = r.controls.entry(id).or_default();
        controls.frame += 1;
        let frame = controls.frame;
        controls.handles.retain(|_, (_, last)| *last + 1 >= frame);
        controls.rows.retain(|_, (_, last)| *last + 1 >= frame);
    });
}

/// A test may run one app after the other in the same thread. Each counts its handles from the beginning, so those of the
/// last one would be mistaken for its own.
#[cfg(test)]
pub fn start_over() {
    READER.take();
}

/// Forgets a window that was closed.
pub fn forget(window: WindowId) {
    // When the app ends this may be gone already.
    let _ = READER.try_with(|r| r.borrow_mut().controls.remove(&window));
}

/// What is made while this is there lies below something that is open.
pub struct Behind(bool);

pub fn behind(on: bool) -> Behind {
    READER.with_borrow_mut(|r| {
        let before = r.behind;
        r.behind |= on;
        Behind(before)
    })
}

fn is_behind() -> bool {
    READER.with_borrow(|r| r.behind)
}

/// A long list, which makes its lines later than the rest. The arrow keys go through all of them.
pub struct Rows {
    name: &'static str,
    behind: bool,
    scroll: UniformListScrollHandle,
}

impl Rows {
    pub fn of(name: &'static str, count: usize) -> Self {
        READER.with_borrow_mut(|r| {
            let behind = r.behind;
            let lists = r
                .window
                .map(|w| &mut r.controls.entry(w).or_default().lists);
            let scroll = lists.map_or_else(UniformListScrollHandle::new, |lists| {
                let list = lists.entry(name).or_default();
                list.1 = count;
                list.0.clone()
            });
            Self {
                name,
                behind,
                scroll,
            }
        })
    }

    pub fn scroll(&self) -> UniformListScrollHandle {
        self.scroll.clone()
    }

    /// Makes the lines in sight.
    pub fn lines<T, L>(
        &self,
        all: &[T],
        range: Range<usize>,
        mut line: impl FnMut(usize, &T) -> L,
    ) -> Vec<L> {
        let _behind = behind(self.behind);
        let some = all.get(range.clone()).unwrap_or_default();
        let mut made = Vec::with_capacity(some.len());
        // The list makes its first line once more to see how high lines are. That one is never drawn, so the keyboard
        // cannot go there.
        let measuring = range == (0..1) && all.len() > 1;
        for (item, i) in some.iter().zip(range) {
            READER.with_borrow_mut(|r| r.row = (!measuring).then_some((self.name, i)));
            made.push(line(i, item));
        }
        READER.with_borrow_mut(|r| r.row = None);
        made
    }
}

/// The line of a long list that has this handle.
fn row_of(handle: &FocusHandle) -> Option<Row> {
    READER.with_borrow(|r| {
        let mut rows = r.controls.get(&r.window?)?.rows.iter();
        rows.find(|(_, (h, _))| h == handle).map(|(row, _)| *row)
    })
}

/// The next line, or the one before.
fn row_after((list, i): Row, back: bool) -> Option<Row> {
    let count = READER.with_borrow(|r| Some(r.controls.get(&r.window?)?.lists.get(list)?.1))?;
    let next = if back { i.checked_sub(1)? } else { i + 1 };
    (next < count).then_some((list, next))
}

fn handle_of(row: Row) -> Option<FocusHandle> {
    READER.with_borrow(|r| {
        let rows = &r.controls.get(&r.window?)?.rows;
        rows.get(&row).map(|(handle, _)| handle.clone())
    })
}

fn scroll_to(row: Row) {
    READER.with_borrow(|r| {
        let controls = r.window.and_then(|w| r.controls.get(&w));
        if let Some((list, _)) = controls.and_then(|c| c.lists.get(row.0)) {
            list.scroll_to_item(row.1, ScrollStrategy::Nearest);
        }
    });
}

impl Drop for Behind {
    fn drop(&mut self) {
        READER.with_borrow_mut(|r| r.behind = self.0);
    }
}

fn is_active() -> bool {
    READER.with_borrow(|r| r.active && !r.behind)
}

/// Whether this may say that it is the chosen one. Only one can.
fn claim() -> bool {
    READER.with_borrow_mut(|r| r.active && !r.behind && !std::mem::replace(&mut r.claimed, true))
}

/// The handle of a control, unless it lies behind something.
fn handle(id: ElementId) -> Option<FocusHandle> {
    READER.with_borrow_mut(|r| {
        let count = r.ids.entry(id.clone()).or_default();
        *count += 1;
        let key = (id, *count);
        let controls = r.controls.entry(r.window?).or_default();
        let frame = controls.frame;
        let handle = match controls.handles.get_mut(&key) {
            Some((handle, last)) => {
                *last = frame;
                handle.clone()
            }
            None => {
                let new = r.spare.pop()?;
                controls.handles.insert(key, (new.clone(), frame));
                new
            }
        };
        if r.behind {
            return None;
        }
        // The line itself is made after what is in it.
        if let Some(row) = r.row {
            controls.rows.insert(row, (handle.clone(), frame));
        }
        Some(handle)
    })
}

/// The handle of a text field.
fn field(name: &'static str) -> Option<FocusHandle> {
    READER.with_borrow_mut(|r| {
        let fields = &mut r.controls.entry(r.window?).or_default().fields;
        match fields.get(name) {
            Some(handle) => Some(handle.clone()),
            None => {
                let new = r.spare.pop()?;
                fields.insert(name, new.clone());
                Some(new)
            }
        }
    })
}

/// The field after this one of a form, or the one before. Outside of it the keyboard goes to what comes next there.
pub fn beside(fields: &[&'static str], place: usize, back: bool) -> Option<&'static str> {
    let next = if back {
        place.checked_sub(1)?
    } else {
        place + 1
    };
    fields.get(next).copied()
}

/// The text field that has this handle.
fn field_of(handle: &FocusHandle) -> Option<&'static str> {
    READER.with_borrow(|r| {
        let fields = &r.controls.get(&r.window?)?.fields;
        fields.iter().find(|(_, h)| *h == handle).map(|(n, _)| *n)
    })
}

/// What a screen reader says for a text: without the small signs that point somewhere.
fn said(text: &str) -> &str {
    let sign = |c: char| {
        c.is_whitespace()
            || matches!(c, '\u{2190}'..='\u{21ff}' | '\u{25a0}'..='\u{27bf}' | '\u{2039}' | '\u{203a}' | '\u{22ee}' | '\u{22ef}')
    };
    text.trim_matches(sign)
}

/// A text that a screen reader finds.
pub struct Said {
    id: ElementId,
    text: SharedString,
}

/// The same text, or one that a screen reader finds if there is one. `at` is where in the code it comes from.
pub fn text(text: SharedString, at: &'static Location<'static>) -> gpui::AnyElement {
    if !is_active() || said(&text).is_empty() {
        return text.into_any_element();
    }
    let count = READER.with_borrow_mut(|r| {
        let count = r.texts.entry(at).or_default();
        *count += 1;
        *count
    });
    let mut hasher = DefaultHasher::new();
    (at, count).hash(&mut hasher);
    let id = ElementId::Integer(hasher.finish());
    Said { id, text }.into_any_element()
}

impl Element for Said {
    type RequestLayoutState = <SharedString as Element>::RequestLayoutState;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn a11y_role(&self) -> Option<Role> {
        Some(Role::Label)
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        node.set_value(said(&self.text));
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.text.request_layout(None, inspector, window, cx)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.text
            .prepaint(None, inspector, bounds, layout, window, cx)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.text
            .paint(None, inspector, bounds, layout, &mut (), window, cx)
    }
}

/// The frame around what the keyboard has reached. It also notes where that is.
fn ring(handle: FocusHandle) -> impl IntoElement {
    canvas(
        move |itself, window, _| {
            let around = window.content_mask().bounds;
            PLACE.with_borrow_mut(|place| {
                let done = place.as_ref().is_some_and(|p| p.done && p.handle == handle);
                *place = Some(Place {
                    handle,
                    itself,
                    around,
                    done,
                });
            });
        },
        |bounds, (), window, _| {
            let radius = px(theme().radius.max(3.0));
            let ring = gpui::outline(bounds, rgb(hue().accent), gpui::BorderStyle::Solid);
            window.paint_quad(ring.border_widths(px(2.0)).corner_radii(radius));
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Takes the place of the trait of GPUI with the same name.
pub trait StatefulInteractiveElement: gpui::StatefulInteractiveElement {
    fn overflow_x_scroll(self) -> Self {
        gpui::StatefulInteractiveElement::overflow_x_scroll(self)
    }

    fn overflow_y_scroll(self) -> Self {
        gpui::StatefulInteractiveElement::overflow_y_scroll(self)
    }

    /// The wheel only moves it to the side with Shift.
    fn restrict_scroll_to_axis(self) -> Self {
        gpui::StatefulInteractiveElement::restrict_scroll_to_axis(self)
    }

    fn track_scroll(self, handle: &ScrollHandle) -> Self {
        gpui::StatefulInteractiveElement::track_scroll(self, handle)
    }

    fn on_hover(self, listener: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        gpui::StatefulInteractiveElement::on_hover(self, listener)
    }

    fn role(self, role: Role) -> Self {
        gpui::StatefulInteractiveElement::role(self, role)
    }

    /// Something to press, with the mouse, a finger, the keyboard or a screen reader.
    fn on_click(self, listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self
    where
        Self: Element + gpui::ParentElement,
    {
        let listener = Rc::new(listener);
        let press = listener.clone();
        let this = gpui::StatefulInteractiveElement::on_click(self, move |event, window, cx| {
            press(event, window, cx)
        });
        let this = match this.a11y_role() {
            // Only a mouse can point into it.
            Some(Role::Image) => return this,
            // They have their handle already, and the keyboard is in the search while it chooses.
            Some(Role::TextInput | Role::SpinButton | Role::ListBoxOption) => this,
            role => this.control(role.unwrap_or(Role::Button)),
        };
        // GPUI would click with the mouse in the middle, where something else may be.
        let press = move |_: Option<&accesskit::ActionData>, window: &mut Window, cx: &mut App| {
            listener(&ClickEvent::Keyboard(Default::default()), window, cx)
        };
        gpui::StatefulInteractiveElement::on_a11y_action(this, AccessibleAction::Click, press)
    }

    /// Something the keyboard reaches and a screen reader finds.
    fn control(self, role: Role) -> Self
    where
        Self: Element + gpui::ParentElement,
    {
        let id = gpui::Element::id(&self);
        self.held(role, id.and_then(handle))
    }

    /// The same for a text field.
    fn text_field(self, name: &'static str) -> Self
    where
        Self: Element + gpui::ParentElement,
    {
        let handle = field(name).filter(|_| !is_behind());
        self.held(Role::TextInput, handle)
    }

    #[doc(hidden)]
    fn held(self, role: Role, handle: Option<FocusHandle>) -> Self
    where
        Self: Element + gpui::ParentElement,
    {
        let Some(handle) = handle else {
            return self;
        };
        let focused = READER.with_borrow(|r| r.focused.as_ref() == Some(&handle));
        let mut this = gpui::StatefulInteractiveElement::role(self, role)
            .track_focus(&handle.clone().tab_index(0).tab_stop(true));
        if focused {
            this.extend([ring(handle).into_any_element()]);
        }
        this
    }

    /// What a screen reader calls it. The name is translated.
    fn named(self, name: impl Into<SharedString>) -> Self {
        if !cfg!(test) && !is_active() {
            return self;
        }
        gpui::StatefulInteractiveElement::aria_label(self, t(name))
    }

    /// Whether it is switched on or chosen.
    fn pressed(self, on: bool) -> Self {
        gpui::StatefulInteractiveElement::aria_toggled(
            self,
            match on {
                true => Toggled::True,
                false => Toggled::False,
            },
        )
    }

    /// What it is set to or shows, for a screen reader.
    fn valued(self, value: impl Into<SharedString>) -> Self {
        gpui::StatefulInteractiveElement::aria_value(self, t(value))
    }

    /// How far a slider is, and how much one step is.
    fn percent(self, value: f32, step: f32) -> Self {
        use gpui::StatefulInteractiveElement as Gpui;
        let this = Gpui::aria_numeric_value(self, value.into());
        let this = Gpui::aria_min_numeric_value(this, 0.0);
        let this = Gpui::aria_max_numeric_value(this, 100.0);
        Gpui::aria_numeric_value_step(this, step.into())
    }

    /// The same as a number, which is all that Linux passes on.
    fn megahertz(self, value: f64) -> Self {
        gpui::StatefulInteractiveElement::aria_numeric_value(self, value)
    }

    /// Something a screen reader can do with it besides pressing it.
    fn on_reader(
        self,
        action: AccessibleAction,
        run: impl Fn(Option<accesskit::ActionData>, &mut Window, &mut App) + 'static,
    ) -> Self {
        gpui::StatefulInteractiveElement::on_a11y_action(self, action, move |data, window, cx| {
            run(data.cloned(), window, cx)
        })
    }

    /// Something to look at that a screen reader only names.
    fn picture(self, name: impl Into<SharedString>) -> Self {
        // Behind something it is nothing at all, like the buttons there.
        if is_behind() {
            return self;
        }
        StatefulInteractiveElement::role(self, Role::Image).named(name)
    }

    /// A part of the window with a name.
    fn part(self, role: Role, name: impl Into<SharedString>) -> Self {
        match is_active() {
            true => StatefulInteractiveElement::role(self, role).named(name),
            false => self,
        }
    }

    /// Lies over the rest and is what counts now.
    fn in_front(self, name: impl Into<SharedString>) -> Self {
        let this = self.part(Role::Dialog, name);
        match claim() {
            true => gpui::StatefulInteractiveElement::aria_active_descendant(this),
            false => this,
        }
    }

    /// One of several of which the arrow keys choose one, while the keyboard types somewhere else.
    fn one_of(self, name: impl Into<SharedString>, chosen: bool) -> Self {
        let this = StatefulInteractiveElement::role(self, Role::ListBoxOption).named(name);
        let this = gpui::StatefulInteractiveElement::aria_selected(this, chosen);
        match chosen && claim() {
            true => gpui::StatefulInteractiveElement::aria_active_descendant(this),
            false => this,
        }
    }

    /// A message that a screen reader says when it appears.
    fn announced(self, text: impl Into<SharedString>) -> Self {
        let this = self.part(Role::Status, text);
        gpui::StatefulInteractiveElement::a11y_synthetic_children(this, |b| {
            b.parent_node().set_live(accesskit::Live::Polite)
        })
    }
}

impl<T: gpui::StatefulInteractiveElement> StatefulInteractiveElement for T {}

/// What can lie over a screen, from the lowest to the highest.
pub const SHEET: u8 = 1;
pub const POPUP: u8 = 2;
pub const MENU: u8 = 4;
pub const DIALOG: u8 = 8;
pub const HINT: u8 = 16;
pub const SEARCH: u8 = 32;

/// Whether something of what is open lies over this.
pub fn is_below(this: u8, open: u8) -> bool {
    open >= this << 1
}

/// Where the keyboard is in a window.
#[derive(Default)]
pub struct Steering {
    /// What is open above the screen, one bit for each.
    open: u8,
    /// Where the keyboard was before something was opened, and what was open then.
    before: Vec<(u8, FocusHandle)>,
    field: Option<&'static str>,
    /// The field was reached with the keyboard.
    by_keys: bool,
    /// Tab was pressed in a field; true for backwards.
    step: Option<bool>,
    /// Something was opened with the keyboard, which goes there as soon as it is drawn.
    enter: bool,
    /// The line of a long list to go to, whether backwards, and how many frames may pass until it is there.
    row: Option<(Row, bool, u8)>,
}

impl Station {
    fn steering(&mut self) -> &mut Steering {
        self.steering
            .entry(self.inside.map(|i| i.module))
            .or_default()
    }

    /// Whether the field in which one types was reached with the keyboard.
    pub fn went_by_keys(&mut self) -> bool {
        self.steering().by_keys
    }

    /// What lies over the screen of the main window, one bit for each.
    pub fn open_over(&self) -> u8 {
        let menus = self.front.is_none();
        let phone = self.phone.on && self.has_phone_sheet();
        let sheet = !self.welcome.is_open() && !self.cards.open && (self.tablet.covers() || phone);
        [
            (SHEET, sheet),
            (POPUP, menus && self.popup.is_some()),
            (
                MENU,
                menus && (self.menu.is_some() || self.cluster.list.menu.is_some()),
            ),
            (DIALOG, self.dialog.is_some()),
            (HINT, menus && self.hint.is_some()),
            (SEARCH, menus && self.search.is_open()),
        ]
        .into_iter()
        .filter(|(_, open)| *open)
        .fold(0, |all, (bit, _)| all | bit)
    }

    /// Moves the keyboard to where it has to be now. `open` are the things that lie over the screen.
    pub fn follow_focus(
        &mut self,
        root: &FocusHandle,
        open: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focused = window.focused(cx).filter(|h| h != root);
        // What is typed belongs to the window that was used last.
        let here = self.front == self.inside.map(|i| i.module);
        let editing = self.editing.filter(|_| here);
        let steering = self.steering();
        let entering = std::mem::take(&mut steering.enter);
        if steering.open != open {
            let more = open & !steering.open != 0;
            let was = std::mem::replace(&mut steering.open, open);
            if more {
                if let Some(focused) = focused.clone() {
                    steering.before.push((was, focused));
                    // The search has the keys itself.
                    steering.enter = open & SEARCH == 0;
                }
                window.focus(root, cx);
            } else {
                let place = steering.before.iter().position(|(o, _)| *o == open);
                let handle = place.map(|p| steering.before.split_off(p).swap_remove(0).1);
                window.focus(handle.as_ref().unwrap_or(root), cx);
            }
            if open == 0 {
                steering.before.clear();
            }
        } else if entering && focused.is_none() && editing.is_none() {
            self.step_focus(false, window, cx);
        }

        if let Some((row, back, left)) = self.steering().row.take() {
            let wanted = match handle_of(row) {
                Some(handle) => {
                    window.focus(&handle, cx);
                    None
                }
                None if left > 0 => Some((row, back, left - 1)),
                // A heading. What it stands above is further on.
                None => row_after(row, back).map(|row| {
                    scroll_to(row);
                    (row, back, FRAMES)
                }),
            };
            if wanted.is_some() {
                self.steering().row = wanted;
                cx.defer(|cx| cx.refresh_windows());
            }
        }

        let focused = window.focused(cx).filter(|h| h != root);
        let steering = self.steering();
        let before = std::mem::replace(&mut steering.field, editing);
        match editing {
            Some(name) if before != editing => {
                steering.by_keys = before.is_some() && steering.by_keys || focused.is_some();
                if let Some(handle) = field(name)
                    && (steering.by_keys || window.is_a11y_active())
                {
                    window.focus(&handle, cx);
                }
            }
            // A screen reader went somewhere else.
            Some(name) if let Some(focused) = focused => {
                let there = field_of(&focused);
                if there != Some(name) {
                    self.editing = there;
                    self.steering().field = there;
                }
            }
            None if let Some(name) = before => {
                let step = steering.step.take();
                let stays = steering.by_keys;
                match (step, field(name)) {
                    (Some(back), Some(handle)) => {
                        window.focus(&handle, cx);
                        self.step_focus(back, window, cx);
                    }
                    _ if stays => {}
                    _ => window.focus(root, cx),
                }
            }
            _ => {}
        }
    }

    /// To the next control, or the one before. In a text field one can type at once.
    fn step_focus(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        match back {
            true => window.focus_prev(cx),
            false => window.focus_next(cx),
        }
        if let Some(name) = window.focused(cx).as_ref().and_then(field_of) {
            self.edit(name);
            let steering = self.steering();
            (steering.field, steering.by_keys) = (Some(name), true);
        }
    }

    /// Keys that move between the controls or belong to the one the keyboard is at. Returns whether it was one.
    pub fn steer(
        &mut self,
        root: &FocusHandle,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.search.is_open() || self.records_key() {
            return false;
        }
        READER.with_borrow_mut(|r| r.window = Some(window.window_handle().window_id()));
        let key = &event.keystroke;
        let other = key.modifiers.control || key.modifiers.alt || key.modifiers.platform;
        let at_control = !root.is_focused(window);
        if self.editing.is_some() {
            // Space and Enter are for the text.
            window.prevent_default();
            if key.key == "tab" && !other {
                self.steering().step = Some(key.modifiers.shift);
            }
            return false;
        }
        match key.key.as_str() {
            "tab" if !other => self.step_focus(key.modifiers.shift, window, cx),
            "down" | "up"
                if !other
                    && (self.popup.is_some()
                        || self.menu.is_some()
                        || self.cluster.list.menu.is_some()) =>
            {
                self.step_focus(key.key == "up", window, cx)
            }
            "down" | "up"
                if !other && let Some(row) = window.focused(cx).as_ref().and_then(row_of) =>
            {
                let back = key.key == "up";
                if let Some(next) = row_after(row, back) {
                    scroll_to(next);
                    self.steering().row = Some((next, back, FRAMES));
                    if self.screen == Screen::Logbook && next.0 == "contacts" {
                        self.arrive_at_contact(next.1);
                    }
                }
            }
            // A frequency was typed. Going away and back keeps the key from pressing the control as well.
            "enter" if at_control && !self.entry.is_empty() => {
                if let Some(handle) = window.focused(cx) {
                    window.focus(root, cx);
                    window.focus(&handle, cx);
                }
                return false;
            }
            // Pressed when the key is let go.
            "enter" | "space" if at_control && !key.modifiers.modified() => {}
            "escape" if at_control && self.steering().open == 0 => {
                window.focus(root, cx);
                return false;
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// After a key: Tab in a form goes to its next field, and then there is nothing to do.
    pub fn steered(&mut self) {
        if self.editing.is_some() {
            self.steering().step = None;
        }
    }

    /// Moves this list if the control with the focus is in it and not in sight.
    pub fn show_focused(&self, list: &ScrollHandle) {
        let focused = READER.with_borrow(|r| r.focused.clone());
        let Some(Place {
            handle,
            itself,
            around,
            done,
        }) = PLACE.with_borrow(Clone::clone)
        else {
            return;
        };
        let shown = list.bounds();
        if done || focused != Some(handle) || shown.intersect(&around) != around {
            return;
        }
        // Only once, so that the list can still be moved.
        PLACE.with_borrow_mut(|p| p.iter_mut().for_each(|p| p.done = true));
        bring_into_view(list, itself);
    }
}
