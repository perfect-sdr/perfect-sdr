// SPDX-License-Identifier: MPL-2.0

//! What other programs can do with single spots, the whole list and the own filters.

use perfect_sdr_cluster::Spot;
use serde_json::{Value, json};

use super::Given;
use crate::cluster::deeds::{Deed, SpotFile};
use crate::station::Station;

impl Station {
    /// The newest spot of a station, near a frequency if one is given.
    pub(super) fn spot_of(&self, call: &str, hz: Option<f64>) -> Result<Spot, String> {
        let near = |s: &&Spot| hz.is_none_or(|hz| (s.frequency - hz).abs() < 3e3);
        let called = |s: &&Spot| s.call == call && near(s);
        let spot = self.cluster.spots.iter().find(called).cloned();
        spot.ok_or(format!("There is no spot of {call}"))
    }

    /// Runs an action of the list. `None` if it is one of the others.
    pub(super) fn spot_list_command(&mut self, given: &Given) -> Result<Option<Value>, String> {
        let action = given.text("action")?.unwrap_or_default();
        let title = || {
            let title = given.text("title")?;
            title.ok_or(format!("{action} needs title"))
        };
        let deed = match action.as_str() {
            "look_up" => Deed::LookUp,
            "log" => Deed::Log,
            "earlier" => Deed::Earlier,
            "park" => Deed::Park,
            "remove" => Deed::Remove,
            "leave_out" => Deed::LeaveOut,
            "leave_out_spotter" => Deed::LeaveOutSpotter,
            "list_text" => return Ok(Some(json!({"text": self.spots_as_text()}))),
            "save" => {
                let done = self.save_spot_file(SpotFile::List)?;
                return Ok(Some(json!({"result": done})));
            }
            "filters" => return Ok(Some(self.filters_state())),
            "save_filter" => {
                let text = given.text("filter_text")?;
                self.replace_filters(&text.ok_or("save_filter needs filter_text")?)?;
                return Ok(Some(self.filters_state()));
            }
            "delete_filter" => {
                self.delete_filter(&title()?)?;
                return Ok(Some(self.filters_state()));
            }
            _ => return Ok(None),
        };
        let call = given.text("call")?.map(|c| c.trim().to_uppercase());
        let call = call.ok_or(format!("{action} needs call"))?;
        let spot = self.spot_of(&call, given.number("frequency_hz")?)?;
        if deed == Deed::Park {
            let comment = given.text("comment")?.unwrap_or_default();
            self.send_to_park_as(&spot, &comment)?;
            return Ok(Some(json!({
                "result": "The spot is on its way. What came of it is told on the screen and in the notice of the state"
            })));
        }
        self.do_deed(deed, &spot);
        if deed == Deed::Earlier {
            let known = self.cluster.spots.of(&call).into_iter();
            let known: Vec<_> = known.map(|s| self.spot_json(s)).collect();
            return Ok(Some(json!({"spots": known})));
        }
        Ok(Some(json!({"call": spot.call, "done": deed.label()})))
    }

    fn filters_state(&self) -> Value {
        json!({
            "chosen": self.option(crate::cluster::SET), "all": Self::filter_names(),
            "own": self.filters_as_text(),
        })
    }

    /// What the columns of the list show beyond the spot itself.
    pub(super) fn spot_details(&self, spot: &Spot) -> Value {
        let facts = self.facts(spot);
        let dx = facts.dx.as_ref();
        json!({
            "listens_hz": spot.qsx, "doubtful": spot.doubtful, "reports": spot.spotters,
            "distance_km": facts.distance_km.map(f64::round),
            "bearing": self.way_to_spot(spot).map(|w| w.bearing.round()),
            "continent": dx.map(|d| &d.continent), "cq_zone": dx.map(|d| d.cq), "itu_zone": dx.map(|d| d.itu),
            "prefix": facts.wpx, "new_for_the_log": facts.new.to_string(),
        })
    }
}
