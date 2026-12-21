//! The caps in the window (M3 plan 18.3, D76): a media's patch PNGs loaded
//! as a job, never on the UI thread, and its `MediaCaps` made there too;
//! the caps followed through every edit, undo and redo, a change of
//! numbers alone updating the shown media's `MediaCaps` on the UI thread
//! with no file read; one `MediaCaps` for the shown media; and the notice
//! that names each pole whose patch can't be drawn, that pole drawn
//! uncapped. The window has no control of its own for the caps (the
//! plan's scope): agents' `set_caps` and the project file set them.
//!
//! M3.20 unit (b) builds it; at this commit it holds only its tests'
//! names.

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "M3.20 unit (b)"]
    fn a_stale_caps_answer_is_dropped() {
        todo!()
    }

    #[test]
    #[ignore = "M3.20 unit (b)"]
    fn a_pending_caps_job_keeps_the_idle_window_repainting() {
        todo!()
    }

    #[test]
    #[ignore = "M3.20 unit (b)"]
    fn a_numbers_only_change_reads_no_file() {
        todo!()
    }

    #[test]
    #[ignore = "M3.20 unit (b)"]
    fn the_cap_notice_names_each_failing_pole() {
        todo!()
    }
}
