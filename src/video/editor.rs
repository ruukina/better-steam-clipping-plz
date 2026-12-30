//! Editing state of one video. All positions are frame numbers in the [`Timeline`].

use std::sync::Arc;

use crate::video::timeline::Timeline;

/// Length of a new clip in seconds.
const NEW_CLIP_SECONDS: f64 = 30.0;
/// How many clips one video can have.
pub const MAX_CLIPS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Marker {
    /// The current position.
    #[default]
    Playhead,
    /// Start of the selected clip.
    Start,
    /// End of the selected clip. This frame is part of the clip.
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clip {
    pub start: usize,
    pub end: usize,
}

/// Why a new clip cannot be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CannotAdd {
    /// There are already [`MAX_CLIPS`] clips.
    Full,
    /// There is a clip with the same start and end.
    SameClip,
}

#[derive(Debug, Default)]
pub struct Editor {
    clips: Vec<Clip>,
    selected: Option<usize>,
    focus: Marker,
    playhead: usize,
    /// What the frame numbers refer to.
    timeline: Option<Arc<Timeline>>,
}

impl Editor {
    pub fn clips(&self) -> &[Clip] {
        &self.clips
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected_clip(&self) -> Option<Clip> {
        self.selected.map(|index| self.clips[index])
    }

    /// If the frame numbers changed because the video was opened again, updates them to point to
    /// the same times.
    ///
    /// Clips that lost their beginning are shortened to what is left, and clips that are gone are
    /// removed.
    pub fn set_timeline(&mut self, timeline: &Arc<Timeline>) {
        let old = self.timeline.replace(timeline.clone());
        let Some(old) = old.filter(|old| !Arc::ptr_eq(old, timeline)) else {
            return;
        };
        let convert = |frame| timeline.nearest(old.time(frame));
        self.playhead = convert(self.playhead);
        let mut selected = 0;
        for (index, clip) in std::mem::take(&mut self.clips).into_iter().enumerate() {
            let clip = Clip {
                start: convert(clip.start),
                end: convert(clip.end),
            };
            if clip.start < clip.end {
                selected += usize::from(self.selected.is_some_and(|selected| index < selected));
                self.clips.push(clip);
            }
        }
        // If the selected clip was removed, select another by the same rule as `delete_selected`.
        let last = self.clips.len().checked_sub(1);
        self.selected = self.selected.and(last).map(|last| selected.min(last));
        if self.selected.is_none() {
            self.focus = Marker::Playhead;
        }
    }

    /// The marker shown in the video and moved by the step buttons.
    pub fn focus(&self) -> Marker {
        self.focus
    }

    /// Position of a marker. Without a selected clip there is no start or end.
    pub fn frame(&self, marker: Marker) -> Option<usize> {
        match marker {
            Marker::Playhead => Some(self.playhead),
            Marker::Start => self.selected_clip().map(|clip| clip.start),
            Marker::End => self.selected_clip().map(|clip| clip.end),
        }
    }

    pub fn focused_frame(&self) -> usize {
        self.frame(self.focus).unwrap_or(self.playhead)
    }

    pub fn set_focus(&mut self, marker: Marker) {
        if self.frame(marker).is_some() {
            self.focus = marker;
        }
    }

    /// Moves a marker and gives it the focus. The start and end cannot pass each other.
    pub fn move_marker(&mut self, marker: Marker, frame: usize, timeline: &Timeline) {
        let frame = frame.min(timeline.last());
        match (marker, self.selected) {
            (Marker::Playhead, _) => self.playhead = frame,
            (Marker::Start, Some(index)) => {
                let clip = &mut self.clips[index];
                clip.start = frame.min(clip.end.saturating_sub(1));
            }
            (Marker::End, Some(index)) => {
                let clip = &mut self.clips[index];
                clip.end = frame.max(clip.start + 1).min(timeline.last());
            }
            (_, None) => return,
        }
        self.focus = marker;
    }

    /// The clip to make around the playhead, or the reason it cannot be made.
    ///
    /// At the beginning or end of the video, it extends to the other side to keep its length. If
    /// the video is shorter, it takes all of it.
    pub fn new_clip(&self, timeline: &Timeline) -> Result<Clip, CannotAdd> {
        if self.clips.len() >= MAX_CLIPS {
            return Err(CannotAdd::Full);
        }
        let (first, last) = (timeline.time(0), timeline.time(timeline.last()));
        let center = timeline.time(self.playhead);
        let start = (center - NEW_CLIP_SECONDS / 2.0)
            .min(last - NEW_CLIP_SECONDS)
            .max(first);
        let clip = Clip {
            start: timeline.nearest(start),
            end: timeline.nearest(start + NEW_CLIP_SECONDS),
        };
        if self.clips.contains(&clip) {
            return Err(CannotAdd::SameClip);
        }
        Ok(clip)
    }

    /// Makes a new clip if possible and gives the playhead the focus.
    pub fn add_clip(&mut self, timeline: &Timeline) {
        if let Ok(clip) = self.new_clip(timeline) {
            self.clips.push(clip);
            self.select(self.clips.len() - 1);
            self.focus = Marker::Playhead;
        }
    }

    /// Selects a clip. If the start or end had the focus, it moves to the new clip.
    pub fn select(&mut self, index: usize) {
        if index < self.clips.len() {
            self.selected = Some(index);
        }
    }

    /// Deletes the selected clip and selects the next one, or the previous one if it was the last.
    pub fn delete_selected(&mut self) {
        if let Some(index) = self.selected {
            self.clips.remove(index);
            self.selected = self.clips.len().checked_sub(1).map(|last| index.min(last));
            self.focus = Marker::Playhead;
        }
    }

    /// The clip that contains this frame. The selected clip comes first.
    pub fn clip_at(&self, frame: usize) -> Option<usize> {
        let contains = |clip: &Clip| (clip.start..=clip.end).contains(&frame);
        self.selected
            .filter(|index| contains(&self.clips[*index]))
            .or_else(|| self.clips.iter().position(contains))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 10 frames per second.
    fn timeline(seconds: usize) -> Timeline {
        Timeline::new((0..=seconds * 10).map(|i| i as f64 / 10.0).collect()).unwrap()
    }

    fn clip_around(second: usize, timeline: &Timeline) -> (usize, usize) {
        let mut editor = Editor::default();
        editor.move_marker(Marker::Playhead, second * 10, timeline);
        editor.add_clip(timeline);
        let clip = editor.selected_clip().unwrap();
        (clip.start, clip.end)
    }

    #[test]
    fn new_clips_keep_their_length_near_the_edges() {
        let long = timeline(100);
        assert_eq!(clip_around(50, &long), (350, 650));
        assert_eq!(clip_around(5, &long), (0, 300));
        assert_eq!(clip_around(98, &long), (700, 1000));
        assert_eq!(clip_around(10, &timeline(20)), (0, 200));
    }

    #[test]
    fn adding_a_clip_keeps_showing_the_playhead() {
        let timeline = timeline(100);
        let mut editor = Editor::default();
        editor.move_marker(Marker::Playhead, 500, &timeline);
        editor.add_clip(&timeline);
        assert_eq!(editor.frame(Marker::Start), Some(350));
        assert_eq!(editor.focus(), Marker::Playhead);
        assert_eq!(editor.focused_frame(), 500);

        editor.set_focus(Marker::End);
        editor.move_marker(Marker::End, 700, &timeline);
        editor.add_clip(&timeline);
        assert_eq!(editor.clips().len(), 2);
        assert_eq!(editor.focused_frame(), 500);
    }

    #[test]
    fn start_and_end_do_not_cross() {
        let timeline = timeline(100);
        let mut editor = Editor::default();
        editor.move_marker(Marker::Playhead, 500, &timeline);
        editor.add_clip(&timeline);
        editor.move_marker(Marker::Start, 900, &timeline);
        assert_eq!(editor.frame(Marker::Start), Some(649));
        editor.move_marker(Marker::End, 0, &timeline);
        assert_eq!(editor.frame(Marker::End), Some(650));
        editor.move_marker(Marker::End, 5000, &timeline);
        assert_eq!(editor.frame(Marker::End), Some(1000));
    }

    #[test]
    fn start_and_end_need_a_selected_clip() {
        let timeline = timeline(100);
        let mut editor = Editor::default();
        editor.move_marker(Marker::Start, 10, &timeline);
        editor.set_focus(Marker::End);
        assert_eq!(editor.focus(), Marker::Playhead);

        editor.add_clip(&timeline);
        editor.delete_selected();
        assert_eq!(editor.focus(), Marker::Playhead);
        assert_eq!(editor.selected(), None);
        assert!(editor.clips().is_empty());
    }

    #[test]
    fn a_clip_stays_selected_until_none_are_left() {
        let timeline = timeline(1000);
        let mut editor = Editor::default();
        for second in [100, 200, 300] {
            editor.move_marker(Marker::Playhead, second * 10, &timeline);
            editor.add_clip(&timeline);
        }
        let (second, third) = (editor.clips()[1], editor.clips()[2]);
        editor.select(0);
        editor.set_focus(Marker::Start);
        editor.delete_selected();
        assert_eq!(editor.selected_clip(), Some(second));
        assert_eq!(editor.focus(), Marker::Playhead);

        editor.select(1);
        assert_eq!(editor.selected_clip(), Some(third));
        editor.delete_selected();
        assert_eq!(editor.selected_clip(), Some(second));
        editor.delete_selected();
        assert_eq!(editor.selected(), None);
    }

    #[test]
    fn the_same_clip_is_not_added_twice() {
        let timeline = timeline(20);
        let mut editor = Editor::default();
        editor.add_clip(&timeline);
        editor.move_marker(Marker::Playhead, 150, &timeline);
        assert_eq!(editor.new_clip(&timeline), Err(CannotAdd::SameClip));
        editor.add_clip(&timeline);
        assert_eq!(editor.clips().len(), 1);

        editor.move_marker(Marker::Start, 50, &timeline);
        assert_eq!(editor.new_clip(&timeline), Ok(Clip { start: 0, end: 200 }));
        editor.add_clip(&timeline);
        assert_eq!(editor.clips().len(), 2);
    }

    #[test]
    fn clips_are_limited() {
        let timeline = timeline(1000);
        let mut editor = Editor::default();
        for second in 1..=MAX_CLIPS {
            editor.move_marker(Marker::Playhead, second * 500, &timeline);
            editor.add_clip(&timeline);
        }
        editor.move_marker(Marker::Playhead, 9000, &timeline);
        assert_eq!(editor.new_clip(&timeline), Err(CannotAdd::Full));
        editor.delete_selected();
        assert!(editor.new_clip(&timeline).is_ok());
    }

    #[test]
    fn clips_follow_their_time_when_the_beginning_is_deleted() {
        let whole = Arc::new(timeline(100));
        let clip = |start, end| Clip { start, end };
        let clips = vec![clip(0, 100), clip(150, 400), clip(500, 600)];
        // Everything before 20 seconds is gone.
        let rest = Timeline::new((200..=1000).map(|i| i as f64 / 10.0).collect());
        let rest = Arc::new(rest.unwrap());
        for (before, after) in [(0, 0), (1, 0), (2, 1)] {
            let mut editor = Editor::default();
            editor.set_timeline(&whole);
            editor.clips = clips.clone();
            editor.selected = Some(before);
            editor.playhead = 700;
            editor.set_timeline(&rest);
            assert_eq!(editor.clips(), [clip(0, 200), clip(300, 400)]);
            assert_eq!(editor.selected(), Some(after));
            assert_eq!(editor.frame(Marker::Playhead), Some(500));
        }

        let mut editor = Editor::default();
        editor.set_timeline(&whole);
        editor.clips = vec![clip(0, 100)];
        editor.selected = Some(0);
        editor.set_focus(Marker::End);
        editor.set_timeline(&rest);
        assert_eq!(
            (editor.selected(), editor.focus()),
            (None, Marker::Playhead)
        );
    }

    #[test]
    fn overlapping_clips_prefer_the_selected_one() {
        let timeline = timeline(100);
        let mut editor = Editor::default();
        editor.move_marker(Marker::Playhead, 300, &timeline);
        editor.add_clip(&timeline);
        editor.move_marker(Marker::Playhead, 400, &timeline);
        editor.add_clip(&timeline);
        assert_eq!(editor.clip_at(350), Some(1));
        editor.select(0);
        assert_eq!(editor.clip_at(350), Some(0));
        assert_eq!(editor.clip_at(500), Some(1));
        assert_eq!(editor.clip_at(900), None);
    }
}
