//! Every built-in plugin has a test of what it does.
//!
//! A plugin passes when its own module (`src/<id>.rs`, `src/<id>/` or `src/<id>_tests.rs`) holds a
//! `#[test]`, or when [`ELSEWHERE`] names the test that checks it. A plugin that is only a switch
//! for a hook of the loader is checked where the hook is, so it gets a row here.

use std::path::{Path, PathBuf};

/// `(plugin id, file under crates/, test function)`.
const ELSEWHERE: &[(&str, &str, &str)] = &[
    (
        "account_panel_server_profile",
        "phoecord-loader/src/hooks/account_profile.rs",
        "the_arguments_are_the_server_the_user_the_point_and_the_handle",
    ),
    (
        "always_expand_roles",
        "phoecord-loader/src/hooks/tweaks.rs",
        "expanding_roles_is_two_patches_all_or_none",
    ),
    (
        "better_gif_picker",
        "phoecord-loader/src/hooks/gif_picker_start.rs",
        "only_a_picker_still_on_the_front_page_is_set",
    ),
    (
        "better_settings",
        "phoecord-loader/src/hooks/tweaks.rs",
        "better_settings_is_one_switch_of_three_patches_on_by_default",
    ),
    (
        "better_upload_button",
        "phoecord-loader/src/hooks/upload_button.rs",
        "shift_keeps_the_menu_and_the_opener_goes_before_the_keys",
    ),
    (
        "color_sighted",
        "phoecord-loader/src/hooks/tweaks.rs",
        "color_sighted_is_three_patches_all_or_none",
    ),
    (
        "composer_select",
        "phoecord-loader/src/hooks/line_select.rs",
        "one_line_goes_to_the_start_and_the_end_of_the_text",
    ),
    (
        "ctrl_enter_send",
        "phoecord-loader/src/hooks/ctrl_enter.rs",
        "a_bare_enter_becomes_shift_enter_and_ctrl_enter_becomes_enter",
    ),
    (
        "disable_call_idle",
        "phoecord-loader/src/hooks/tweaks.rs",
        "call_idle_has_a_switch_for_each_timer_and_both_default_on",
    ),
    (
        "dont_round_my_timestamps",
        "phoecord-loader/src/hooks/tweaks.rs",
        "rounding_down_is_eight_patches_all_or_none",
    ),
    (
        "emoji_set",
        "phoecord-loader/src/hooks/emoji_set.rs",
        "names_match_whatever_case_separator_and_selector",
    ),
    (
        "gif_paste",
        "phoecord-loader/src/hooks/gif_paste.rs",
        "a_link_is_pasted_with_a_space_and_anything_else_is_not_taken",
    ),
    (
        "hide_composer_buttons",
        "phoecord-loader/src/hooks/tweaks.rs",
        "the_gift_button_and_the_muted_badge_are_switches_of_their_own",
    ),
    (
        "hide_nitro_clutter",
        "phoecord-loader/src/hooks/hide_nitro_clutter.rs",
        "the_defaults_hide_all_but_icymi_and_each_setting_turns_one_off_or_on",
    ),
    (
        "horizontal_server_list",
        "phoecord-loader/src/hooks/server_row.rs",
        "a_marker_turns_to_the_rows_edge",
    ),
    (
        "menu_rows",
        "phoecord-loader/src/ui/menu_rows.rs",
        "named_rows_go_first_in_their_own_section_and_hidden_ones_are_left_out",
    ),
    (
        "more_accounts",
        "phoecord-loader/src/hooks/tweaks.rs",
        "the_account_count_is_clamped_and_five_writes_nothing",
    ),
    (
        "more_quick_reactions",
        "phoecord-loader/src/hooks/tweaks.rs",
        "the_reaction_count_is_clamped_and_defaults_to_five",
    ),
    (
        "muted_servers_activity_badge",
        "phoecord-loader/src/hooks/tweaks.rs",
        "the_gift_button_and_the_muted_badge_are_switches_of_their_own",
    ),
    (
        "no_accidental_calls",
        "phoecord-loader/src/hooks/calls.rs",
        "on_when_enabled",
    ),
    (
        "no_animations",
        "phoecord-loader/src/hooks/tweaks.rs",
        "no_animations_is_one_switch_of_two_patches_on_by_default",
    ),
    (
        "no_f1",
        "phoecord-loader/src/hooks/shortcut.rs",
        "only_f1_key_downs_are_swallowed_and_only_while_on",
    ),
    (
        "no_masked_url_paste",
        "phoecord-loader/src/hooks/no_masked_url_paste.rs",
        "the_selection_goes_only_for_a_link_over_selected_text",
    ),
    (
        "no_mosaic",
        "phoecord-loader/src/hooks/no_mosaic.rs",
        "only_real_multi_item_mosaics_are_split",
    ),
    (
        "no_onboarding_delay",
        "phoecord-loader/src/hooks/tweaks.rs",
        "no_onboarding_delay_is_two_patches_all_or_none",
    ),
    (
        "no_pending_count",
        "phoecord-loader/src/hooks/tweaks.rs",
        "no_pending_count_is_one_switch_on_by_default",
    ),
    (
        "no_system_badge",
        "phoecord-loader/src/hooks/no_system_badge.rs",
        "only_the_unread_state_turns_plain",
    ),
    (
        "notification_volume",
        "phoecord-loader/src/hooks/sounds.rs",
        "each_kind_of_sound_plays_at_its_own_share",
    ),
    (
        "oneko",
        "phoecord-loader/src/ui/oneko.rs",
        "it_runs_toward_the_mouse_ten_pixels_a_step",
    ),
    (
        "plain_folder_icon",
        "phoecord-loader/src/hooks/plain_folder_icon.rs",
        "the_picture_is_centred_in_the_folder_as_an_image_layer",
    ),
    (
        "read_all_notifications_button",
        "phoecord-plugins/src/read_all_notifications.rs",
        "",
    ),
    (
        "secret_ring_tone_enabler",
        "phoecord-loader/src/hooks/sounds.rs",
        "a_ring_command_gets_the_secret_name_and_nothing_else_changes",
    ),
    (
        "software_video_decode",
        "phoecord-loader/src/hooks/video_decode.rs",
        "the_chain_is_skipped_whatever_its_tag",
    ),
    (
        "sticker_server_icons",
        "phoecord-loader/src/hooks/sticker_server_icons.rs",
        "the_hash_is_taken_out_of_an_icon_s_address",
    ),
    (
        "stream_codec_selector",
        "phoecord-loader/src/hooks/codecs.rs",
        "forced_selection_preserves_decoding_and_other_media",
    ),
    (
        "unlocked_avatar_zoom",
        "phoecord-loader/src/ui/avatar_zoom.rs",
        "the_zoom_is_bounded_like_vencords_slider",
    ),
];

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn has_test(dir_or_file: &Path) -> bool {
    if dir_or_file.is_dir() {
        std::fs::read_dir(dir_or_file).is_ok_and(|all| all.flatten().any(|e| has_test(&e.path())))
    } else {
        read(dir_or_file).contains("#[test]")
    }
}

fn own_module_has_a_test(id: &str) -> bool {
    let src = crates().join("phoecord-plugins/src");
    [format!("{id}.rs"), id.to_owned(), format!("{id}_tests.rs")]
        .iter()
        .any(|name| has_test(&src.join(name)))
}

/// Whether `file` has a `#[test]` function named `name` (any test when `name` is empty).
fn is_a_test(file: &str, name: &str) -> bool {
    let text = read(&crates().join(file));
    if name.is_empty() {
        return text.contains("#[test]");
    }
    let Some(at) = text.find(&format!("fn {name}(")) else {
        return false;
    };
    // The attributes stand on the lines above the function.
    text[..at]
        .lines()
        .rev()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take_while(|line| line.starts_with('#') || line.starts_with("//"))
        .any(|line| line == "#[test]")
}

#[test]
fn every_built_in_plugin_has_a_test() {
    let missing: Vec<String> = phoecord_plugins::builtin()
        .iter()
        .map(|p| p.manifest().id.clone())
        .filter(|id| !own_module_has_a_test(id) && !ELSEWHERE.iter().any(|(other, ..)| other == id))
        .collect();
    assert!(
        missing.is_empty(),
        "no test for {missing:?}: add one to the plugin's module, or name the one that checks it \
         in ELSEWHERE"
    );
}

#[test]
fn the_tests_named_elsewhere_exist() {
    let ids: Vec<String> = phoecord_plugins::builtin()
        .iter()
        .map(|p| p.manifest().id.clone())
        .collect();
    for (id, file, test) in ELSEWHERE {
        assert!(ids.iter().any(|i| i == id), "{id} is no built-in plugin");
        assert!(is_a_test(file, test), "{id}: no test {test} in {file}");
    }
}
