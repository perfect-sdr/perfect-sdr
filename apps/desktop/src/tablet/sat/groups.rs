// SPDX-License-Identifier: MPL-2.0

//! The groups a satellite is in, and its pages on the internet.

use gpui::{Context, px};

use super::*;
use crate::orbit::SATELLITES;
use crate::sat::lists::{GROUP, LINK, LINK_NAME};

impl Station {
    pub(super) fn satellite_group_parts(
        &self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let number = SATELLITES[index].number;
        let title = self.title("Groups", "Groups of satellites", cx);
        let mut parts = vec![title.flex_none().pt(px(tight(8.0))).into_any_element()];
        for (i, group) in self.sat.lists.groups.iter().enumerate() {
            let on = group.numbers.contains(&number);
            let count = match group.numbers.len() {
                1 => "1 satellite".to_string(),
                n => format!("{n} satellites"),
            };
            let (turn, rename, delete) = (group.id.clone(), group.id.clone(), group.id.clone());
            let name = group.name;
            let picture = |id: &'static str, picture: &'static str| {
                chip(id, "", false)
                    .px(px(tight(10.0)))
                    .child(icon(picture, wide(17.0), hue().text))
            };
            let line = line()
                .id(("group", i))
                .child(two_lines(raw(name), count))
                .child(
                    picture("rename", "edit")
                        .named("Rename the group")
                        .on_click(Self::act(cx, move |s| {
                            s.texts.insert(GROUP, name.into());
                            s.sat.lists.renames = Some(rename.clone());
                            s.edit(GROUP);
                        })),
                )
                .child(
                    picture("delete", "trash")
                        .named("Delete the group")
                        .on_click(Self::act(cx, move |s| s.delete_group(&delete))),
                )
                .child(
                    checkbox("in group", on)
                        .named("In this group")
                        .on_click(Self::act(cx, move |s| s.put_in_group(&turn, number, !on))),
                );
            parts.push(line.into_any_element());
        }
        let renames = self.sat.lists.renames.is_some();
        let (label, button) = match renames {
            true => ("New name of the group", "Rename"),
            false => ("New group", "Add"),
        };
        let field = self.named_field(label, GROUP, "Such as FM only", cx);
        let line = row()
            .flex_none()
            .gap(px(tight(7.0)))
            .child(field.flex_1().min_w_0())
            .child(
                chip("save group", button, false).on_click(Self::act(cx, Self::save_typed_group)),
            )
            .children(renames.then(|| {
                chip("keep group", "Cancel", false).on_click(Self::act(cx, |s| {
                    s.sat.lists.renames = None;
                    s.texts.insert(GROUP, String::new());
                }))
            }));
        parts.push(line.into_any_element());
        parts
    }

    pub(super) fn link_parts(&self, index: usize, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let title = self.title("Links", "Satellite links", cx);
        let mut parts = vec![title.flex_none().pt(px(tight(8.0))).into_any_element()];
        for (i, link) in self.satellite_links(index).into_iter().enumerate() {
            let own = link.own;
            let address = link.address.trim_start_matches("https://").to_string();
            let line = line()
                .id(("link", i))
                .cursor_pointer()
                .child(two_lines(
                    match own {
                        Some(_) => raw(&link.name),
                        None => link.name.clone().into(),
                    },
                    raw(address),
                ))
                .children(own.map(|own| {
                    chip("delete link", "", false)
                        .px(px(tight(10.0)))
                        .child(icon("trash", wide(17.0), hue().text))
                        .named("Delete the link")
                        .on_click(Self::act(cx, move |s| s.remove_link(index, own)))
                }))
                .child(dim(MORE).flex_none())
                .on_click(Self::act(cx, move |s| s.open_satellite_link(&link)));
            parts.push(line.into_any_element());
        }
        let fields = row()
            .flex_none()
            .gap(px(tight(7.0)))
            .child(
                self.named_field("Address", LINK, "www.amsat.org", cx)
                    .flex_grow(1.4)
                    .flex_basis(px(0.0))
                    .min_w_0(),
            )
            .child(
                self.named_field("Name", LINK_NAME, "None", cx)
                    .flex_1()
                    .min_w_0(),
            )
            .child(chip("add link", "Add", false).on_click(Self::act(cx, Self::add_typed_link)));
        parts.push(fields.into_any_element());
        parts
    }
}
