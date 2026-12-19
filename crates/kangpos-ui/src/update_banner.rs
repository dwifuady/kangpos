use std::path::PathBuf;

use gpui_kit::{AnyElement, Context};
use studio_shell::update_banner as shell;
pub use studio_shell::update_banner::{UpdateCheckOutcome, UpdateState};
use studio_update::{CheckStatus, DEFAULT_CHECKSUMS_ASSET, UpdateConfig};

use crate::studio::KangPosView;
use crate::theme::StudioPalette;

pub const KANGPOS_UPDATE_CONFIG: UpdateConfig = UpdateConfig {
    app_name: "KangPos",
    repository: "dwifuady/kangpos",
    app_exe: "kangpos.exe",
    asset_prefix: "KangPos",
    user_agent_name: "KangPos",
    current_version: env!("CARGO_PKG_VERSION"),
    allow_debug_env_var: "KANGPOS_ALLOW_SELF_UPDATE",
    inno_uninstall_key: Some(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{B4E7C291-8F34-4D6A-9E12-5A8B3C4D7E6F}_is1",
    ),
    checksums_asset: DEFAULT_CHECKSUMS_ASSET,
};

pub(crate) fn new_update_state(updates_root: PathBuf) -> UpdateState {
    UpdateState::new(KANGPOS_UPDATE_CONFIG, updates_root)
}

pub(crate) fn render_update_banner(
    state: &UpdateState,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let entity_dismiss = cx.entity().downgrade();
    let entity_act = cx.entity().downgrade();
    shell::render_update_banner(
        state,
        palette,
        move |_, _, cx| {
            let _ = entity_dismiss.update(cx, |this, cx| {
                this.dismiss_update_notice(cx);
            });
        },
        move |_, _, cx| {
            let _ = entity_act.update(cx, |this, cx| {
                this.act_on_update(cx);
            });
        },
    )
}

impl KangPosView {
    pub(crate) fn run_launch_update_check(&mut self, cx: &mut Context<Self>) {
        if !self.update.supported() || !self.check_for_updates || self.update.busy() {
            return;
        }
        self.start_update_check(false, cx);
    }

    pub(crate) fn check_for_updates_now(&mut self, cx: &mut Context<Self>) {
        if !self.update.supported() {
            self.update.last_check = Some(UpdateCheckOutcome::Unsupported);
            self.set_notice("Automatic updates are disabled in this build", cx);
            cx.notify();
            return;
        }
        if self.update.busy() {
            return;
        }
        self.update.dismissed = false;
        self.start_update_check(true, cx);
    }

    fn start_update_check(&mut self, manual: bool, cx: &mut Context<Self>) {
        let root = self.update.service().updates_root().to_path_buf();
        let mut state = std::mem::replace(&mut self.update, new_update_state(root));
        shell::spawn_update_check(
            cx,
            &mut state,
            manual,
            |this| &mut this.update,
            |this, status, manual, cx| {
                if manual && status == CheckStatus::UpToDate {
                    this.set_notice("KangPos is up to date", cx);
                }
            },
        );
        self.update = state;
    }

    pub(crate) fn act_on_update(&mut self, cx: &mut Context<Self>) {
        let root = self.update.service().updates_root().to_path_buf();
        let mut state = std::mem::replace(&mut self.update, new_update_state(root));
        shell::spawn_update_action(
            cx,
            &mut state,
            |this| &mut this.update,
            |this, _cx| {
                this.flush_before_update_exit();
            },
        );
        self.update = state;
    }

    pub(crate) fn dismiss_update_notice(&mut self, cx: &mut Context<Self>) {
        self.update.dismiss();
        cx.notify();
    }

    pub(crate) fn set_check_for_updates(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.check_for_updates == enabled {
            return;
        }
        self.check_for_updates = enabled;
        let _ = self
            .db
            .set_app_state("check_for_updates", &serde_json::json!(enabled));
        cx.notify();
    }
}
