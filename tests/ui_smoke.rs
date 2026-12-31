//! Headless UI smoke test with a minimal CPU rasterizer.
//!
//! Renders every view without a GPU so layout regressions and panics are
//! caught in CI. Set `JIGIT_UI_SNAPSHOT_DIR` to write PNG previews.

use egui::{Color32, Context, FullOutput, TextureId, epaint};
use egui_kittest::{HarnessBuilder, TestRenderer};
use image::{Rgba, RgbaImage};
use jigit::theme::{Palette, ThemeMode};
use jigit::ui::{JigitApp, View};
use std::collections::HashMap;
use std::path::PathBuf;

const WIDTH: f32 = 1180.0;
const HEIGHT: f32 = 780.0;

#[derive(Default)]
struct CpuRenderer {
    textures: HashMap<TextureId, RgbaImage>,
}

impl TestRenderer for CpuRenderer {
    fn handle_delta(&mut self, delta: &mut epaint::textures::TexturesDelta) {
        for (id, updates) in &delta.set {
            for update in updates {
                let epaint::ImageData::Color(image) = &update.image;
                let [w, h] = image.resolution();
                let mut img = RgbaImage::new(w as u32, h as u32);
                for (i, color) in image.pixels().iter().enumerate() {
                    img.put_pixel((i % w) as u32, (i / w) as u32, Rgba(color.to_array()));
                }
                let [x, y] = update.pos.unwrap_or([0, 0]);
                if x == 0 && y == 0 {
                    self.textures.insert(*id, img);
                } else if let Some(existing) = self.textures.get_mut(id) {
                    image::imageops::overlay(existing, &img, x as i64, y as i64);
                }
            }
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
        delta.clear();
    }

    fn render(&mut self, ctx: &Context, output: &FullOutput) -> Result<RgbaImage, String> {
        let rect = ctx
            .input(|i| i.raw.screen_rect)
            .unwrap_or(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(WIDTH, HEIGHT),
            ));
        let (w, h) = (rect.width(), rect.height());
        let mut canvas = RgbaImage::from_pixel(w as u32, h as u32, Rgba([242, 246, 248, 255]));
        let ppp = output.pixels_per_point.max(1.0);

        for clipped in ctx.tessellate(output.shapes.clone(), ppp) {
            let clip = clipped.clip_rect * ppp;
            let min_x = (clip.left().max(0.0)).floor() as u32;
            let min_y = (clip.top().max(0.0)).floor() as u32;
            let max_x = (clip.right().min(w)).ceil() as u32;
            let max_y = (clip.bottom().min(h)).ceil() as u32;
            if min_x >= max_x || min_y >= max_y {
                continue;
            }
            match clipped.primitive {
                epaint::Primitive::Clear(_) => {
                    for y in min_y..max_y {
                        for x in min_x..max_x {
                            canvas.put_pixel(x, y, Rgba([0, 0, 0, 0]));
                        }
                    }
                }
                epaint::Primitive::Mesh(mesh) => {
                    self.draw_mesh(&mut canvas, &mesh, clip, ppp, min_x, min_y, max_x, max_y);
                }
                epaint::Primitive::Callback(_) => {}
            }
        }
        Ok(canvas)
    }
}

impl CpuRenderer {
    #[allow(clippy::too_many_arguments)]
    fn draw_mesh(
        &self,
        canvas: &mut RgbaImage,
        mesh: &epaint::Mesh,
        clip: epaint::Rect,
        ppp: f32,
        min_x: u32,
        min_y: u32,
        max_x: u32,
        max_y: u32,
    ) {
        let texture = if mesh.texture_id == TextureId::default() {
            None
        } else {
            self.textures.get(&mesh.texture_id)
        };
        for tri in mesh.indices.as_chunks::<3>().0 {
            let a = mesh.vertices[tri[0] as usize];
            let b = mesh.vertices[tri[1] as usize];
            let c = mesh.vertices[tri[2] as usize];
            let ax = a.pos.x * ppp;
            let ay = a.pos.y * ppp;
            let bx = b.pos.x * ppp;
            let by = b.pos.y * ppp;
            let cx = c.pos.x * ppp;
            let cy = c.pos.y * ppp;
            let area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
            if area.abs() < 1e-6 {
                continue;
            }
            let x0 = ax.min(bx).min(cx).max(min_x as f32).floor() as u32;
            let x1 = ax.max(bx).max(cx).min(max_x as f32).ceil() as u32;
            let y0 = ay.min(by).min(cy).max(min_y as f32).floor() as u32;
            let y1 = ay.max(by).max(cy).min(max_y as f32).ceil() as u32;

            for y in y0..y1 {
                for x in x0..x1 {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let w0 = ((bx - px) * (cy - py) - (by - py) * (cx - px)) / area;
                    let w1 = ((cx - px) * (ay - py) - (cy - py) * (ax - px)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -0.001 || w1 < -0.001 || w2 < -0.001 {
                        continue;
                    }
                    if px < clip.left()
                        || px > clip.right()
                        || py < clip.top()
                        || py > clip.bottom()
                    {
                        continue;
                    }
                    let u = w0 * a.uv.x + w1 * b.uv.x + w2 * c.uv.x;
                    let v = w0 * a.uv.y + w1 * b.uv.y + w2 * c.uv.y;
                    let mut col = blend_channels([a.color, b.color, c.color], w0, w1, w2);
                    if let Some(tex) = texture {
                        let tx = (u.clamp(0.0, 1.0) * (tex.width() - 1) as f32).round() as u32;
                        let ty = (v.clamp(0.0, 1.0) * (tex.height() - 1) as f32).round() as u32;
                        if let Some(px_col) = tex.get_pixel_checked(tx, ty) {
                            let alpha = px_col[3] as f32 / 255.0;
                            col = [
                                (col[0] as f32 * alpha + px_col[0] as f32 * (1.0 - alpha)) as u8,
                                (col[1] as f32 * alpha + px_col[1] as f32 * (1.0 - alpha)) as u8,
                                (col[2] as f32 * alpha + px_col[2] as f32 * (1.0 - alpha)) as u8,
                                (col[3] as f32 * alpha + px_col[3] as f32 * (1.0 - alpha)) as u8,
                            ];
                        }
                    }
                    blend_pixel(canvas, x, y, col);
                }
            }
        }
    }
}

fn blend_channels(colors: [Color32; 3], w0: f32, w1: f32, w2: f32) -> [u8; 4] {
    let [a, b, c] = colors.map(|c| c.to_array());
    std::array::from_fn(|i| {
        (a[i] as f32 * w0 + b[i] as f32 * w1 + c[i] as f32 * w2)
            .round()
            .clamp(0.0, 255.0) as u8
    })
}

fn blend_pixel(canvas: &mut RgbaImage, x: u32, y: u32, src: [u8; 4]) {
    let dst = canvas.get_pixel(x, y).0;
    let a = src[3] as f32 / 255.0;
    if a <= 0.0 {
        return;
    }
    let out = [
        (src[0] as f32 * a + dst[0] as f32 * (1.0 - a)) as u8,
        (src[1] as f32 * a + dst[1] as f32 * (1.0 - a)) as u8,
        (src[2] as f32 * a + dst[2] as f32 * (1.0 - a)) as u8,
        255,
    ];
    canvas.put_pixel(x, y, Rgba(out));
}

fn harness() -> egui_kittest::Harness<'static, JigitApp> {
    // Keep the smoke test away from the real user configuration directory.
    if std::env::var_os("JIGIT_CONFIG_DIR").is_none() {
        let dir = std::env::temp_dir().join(format!("jigit-ui-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        // SAFETY: this integration test binary contains a single test, and the
        // variable is set before any application state is created.
        unsafe {
            std::env::set_var("JIGIT_CONFIG_DIR", &dir);
            std::env::set_var("JIGIT_DISABLE_TRAY", "1");
            std::env::set_var("JIGIT_DISABLE_UPDATE_CHECK", "1");
        }
    }
    HarnessBuilder::default()
        .with_size([WIDTH, HEIGHT])
        .renderer(CpuRenderer::default())
        .build_eframe(|cc| {
            let mut app = JigitApp::new(cc);
            app.config.theme = ThemeMode::Light;
            app.enable_demo();
            app
        })
}

fn maybe_save(img: &RgbaImage, name: &str) {
    if let Ok(dir) = std::env::var("JIGIT_UI_SNAPSHOT_DIR") {
        let path = PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&path);
        let _ = img.save(path.join(name));
    }
}

#[test]
fn all_views_render_with_demo_data() {
    let mut h = harness();
    h.run();
    let p = Palette::for_mode(ThemeMode::Light);

    let img = h.render().expect("render dashboard");
    // Sidebar occupies the left 216 pixels and uses the Fjord ink color.
    // Sample the inner margin where no button or label is painted.
    let sidebar_pixel = img.get_pixel(5, 600).0;
    assert_eq!(
        [sidebar_pixel[0], sidebar_pixel[1], sidebar_pixel[2]],
        p.sidebar.to_array()[..3],
        "sidebar should use the Fjord palette"
    );
    maybe_save(&img, "dashboard-all.png");

    // Animated top-bar search expanded with focus.
    h.state_mut().search_open = true;
    h.state_mut().focus_search = true;
    h.run();
    h.run();
    let search_img = h.render().expect("render expanded top search");
    maybe_save(&search_img, "dashboard-search.png");
    h.state_mut().search_open = false;
    h.run();

    let account_id = {
        let accounts = h.state_mut().all_accounts();
        accounts[0].id.clone()
    };
    h.state_mut().set_active_account(Some(account_id.clone()));
    h.run();
    let profile_img = h.render().expect("render profile dashboard");
    maybe_save(&profile_img, "dashboard.png");

    for (view, name) in [
        (View::Repositories, "repositories.png"),
        (View::Notifications, "notifications.png"),
        (View::Compose, "compose.png"),
        (View::Accounts, "accounts.png"),
        (View::Settings, "settings.png"),
        (View::Downloads, "downloads.png"),
    ] {
        h.state_mut().view = view;
        h.run();
        let frame = h.render().expect("render view");
        maybe_save(&frame, name);
    }

    // Settings > Behaviour updates card with an available release preview.
    h.state_mut().view = View::Settings;
    h.state_mut().settings.tab = jigit::ui::settings::SettingsTab::Behaviour;
    h.state_mut().settings.update_result = Some(Ok(jigit::updater::UpdateInfo {
        current_version: "0.1.0".into(),
        latest_version: "0.2.0".into(),
        available: true,
        release_url: "https://github.com/kunibyaka/jigit/releases/tag/v0.2.0".into(),
        notes: "Release notes preview.".into(),
        asset: Some(jigit::updater::UpdateAsset {
            name: "Jigit-0.2.0-x86_64.AppImage".into(),
            download_url: "https://example.test/Jigit.AppImage".into(),
            size: 12_345_678,
        }),
        checksum_url: Some("https://example.test/SHA256SUMS".into()),
        checksum_name: Some("SHA256SUMS".into()),
        appimage_path: None,
        can_self_update: false,
    }));
    h.run();
    let settings_update = h.render().expect("render settings updates");
    maybe_save(&settings_update, "settings-updates.png");
    h.state_mut().settings.update_result = None;
    h.state_mut().settings.tab = jigit::ui::settings::SettingsTab::Appearance;

    h.state_mut().open_owner_profile(&account_id, "mira");
    h.run();
    let owner_img = h.render().expect("render owner profile");
    maybe_save(&owner_img, "owner-profile.png");

    // Pull request composer with the local-git section expanded.
    h.state_mut().view = View::Compose;
    h.state_mut().compose.mode = jigit::ui::compose::ComposeMode::PullRequest;
    h.state_mut().compose.push_local = true;
    h.state_mut().compose.local_path = "/home/example/project".into();
    h.state_mut().compose.local_probe = Some(Ok(jigit::git::LocalRepoInfo {
        branch: "feature/x".into(),
        dirty: true,
        changed_files: 2,
        conflicts: 0,
        remotes: vec!["origin".into()],
        operation: None,
    }));
    h.run();
    let compose_pr_img = h.render().expect("render PR composer with local git");
    maybe_save(&compose_pr_img, "compose-pr.png");
    h.state_mut().compose.mode = jigit::ui::compose::ComposeMode::Issue;
    h.state_mut().compose.push_local = false;

    // Repository detail with demo issues and pull requests.
    h.state_mut().open_repository(&account_id, "acme/relay");
    assert_eq!(
        h.state().current_repository_url().as_deref(),
        Some("https://github.com/acme/relay")
    );
    h.run();
    let repository_img = h.render().expect("render repository code page");
    maybe_save(&repository_img, "repository.png");

    h.state_mut().open_repo_file("src/main.rs".into());
    h.run();
    let repository_file_img = h.render().expect("render repository file viewer");
    maybe_save(&repository_file_img, "repository-file.png");
    h.state_mut().close_repo_file();
    h.run();

    h.state_mut()
        .open_commit_detail("7f3a1c9e5b2d4f60a8c1e2d3b4f5a6c7d8e9f0a1".into());
    h.run();
    let repository_commit_img = h.render().expect("render repository commit detail");
    maybe_save(&repository_commit_img, "repository-commit.png");
    h.state_mut().close_commit_detail();
    h.run();

    h.state_mut().repository_view.page_tab = jigit::ui::repository::RepoPageTab::Issues;
    h.state_mut().repository_view.tab = jigit::ui::repository::RepositoryTab::Issues;
    h.run();
    let repository_issues_img = h.render().expect("render repository issues tab");
    maybe_save(&repository_issues_img, "repository-issues.png");
    if let Some(issue_id) = h
        .state()
        .repository_view
        .issues
        .values()
        .next()
        .and_then(|items| items.first())
        .map(|issue| issue.id.clone())
    {
        h.state_mut().repository_view.selected_item = Some(issue_id);
        h.run();
        let issue_detail = h.render().expect("render repository issue detail");
        maybe_save(&issue_detail, "repository-issue-detail.png");
        h.state_mut().repository_view.selected_item = None;
        h.run();
    }

    h.state_mut().repository_view.page_tab = jigit::ui::repository::RepoPageTab::PullRequests;
    h.state_mut().repository_view.tab = jigit::ui::repository::RepositoryTab::PullRequests;
    if let Some(pull_id) = h
        .state()
        .repository_view
        .pulls
        .values()
        .next()
        .and_then(|items| items.first())
        .map(|pull| pull.id.clone())
    {
        h.state_mut().repository_view.selected_item = Some(pull_id);
    }
    h.state_mut().repository_view.merge_open = true;
    h.run();
    let repository_pulls_img = h.render().expect("render repository pulls");
    maybe_save(&repository_pulls_img, "repository-pulls.png");
    h.state_mut().repository_view.merge_open = false;
    h.state_mut().repository_view.review_open = true;
    h.state_mut().repository_view.review_event = jigit::model::ReviewEvent::RequestChanges;
    h.state_mut()
        .repository_view
        .review_comments
        .push(jigit::model::ReviewCommentInput {
            path: "src/lib.rs".into(),
            line: 12,
            body: "Handle timeouts".into(),
        });
    h.run();
    let repository_review_img = h.render().expect("render repository review composer");
    maybe_save(&repository_review_img, "repository-review.png");
    h.state_mut().repository_view.reset_review_composer();

    // Pull request tabs and the comment composer preview.
    for (tab, name) in [
        (
            jigit::ui::repository::PullDetailTab::Files,
            "repository-pr-files.png",
        ),
        (
            jigit::ui::repository::PullDetailTab::Commits,
            "repository-pr-commits.png",
        ),
        (
            jigit::ui::repository::PullDetailTab::Overview,
            "repository-pr-overview.png",
        ),
    ] {
        h.state_mut().repository_view.pull_detail_tab = tab;
        h.run();
        let frame = h.render().expect("render pull request tab");
        maybe_save(&frame, name);
    }
    h.state_mut().repository_view.comment_preview = true;
    h.state_mut().repository_view.comment_draft =
        "Thanks **@mira** for the review!\n\n- [x] tests pass".into();
    h.run();
    let comment_preview = h.render().expect("render comment preview");
    maybe_save(&comment_preview, "repository-comment-preview.png");
    h.state_mut().repository_view.comment_preview = false;
    h.state_mut().repository_view.comment_draft.clear();

    // Repository settings form (admin controls in demo mode).
    h.state_mut().open_repo_settings();
    h.state_mut().repository_view.settings_new_name = "relay-renamed".into();
    h.state_mut().repository_view.settings_topics = "rust, gui".into();
    h.run();
    let repo_settings = h.render().expect("render repository settings");
    maybe_save(&repo_settings, "repository-settings.png");
    h.state_mut().repository_view.repo_settings_open = false;
    h.run();

    for (tab, name) in [
        (
            jigit::ui::repository::RepoPageTab::Releases,
            "repository-releases.png",
        ),
        (
            jigit::ui::repository::RepoPageTab::Activity,
            "repository-activity.png",
        ),
    ] {
        h.state_mut().repository_view.page_tab = tab;
        h.run();
        let frame = h.render().expect("render repository tab");
        maybe_save(&frame, name);
    }

    // In-app tag detail page opened from the Releases tab tags list.
    if let Some(tag) = h
        .state()
        .repository_view
        .tags
        .values()
        .next()
        .and_then(|tags| tags.first())
        .cloned()
    {
        h.state_mut().open_tag_page(tag);
        h.run();
        let tag_img = h.render().expect("render tag detail page");
        maybe_save(&tag_img, "repository-tag.png");
    }
    h.state_mut().open_repository(&account_id, "acme/relay");
    h.run();

    // Command palette overlay.
    h.state_mut().view = View::Dashboard;
    h.state_mut().open_palette();
    h.run();
    let palette_img = h.render().expect("render command palette");
    maybe_save(&palette_img, "command-palette.png");
    h.state_mut().close_palette();
    h.run();

    // Russian localization smoke check: Settings page renders translated strings.
    h.state_mut().config.language = jigit::i18n::Language::Russian;
    jigit::i18n::set_language(jigit::i18n::Language::Russian);
    h.state_mut().view = View::Settings;
    h.run();
    let russian_settings = h.render().expect("render Russian settings");
    maybe_save(&russian_settings, "settings-ru.png");
    h.state_mut().config.language = jigit::i18n::Language::English;
    jigit::i18n::set_language(jigit::i18n::Language::English);
    h.state_mut().view = View::Dashboard;
    h.run();

    // Cross-repository Issues / Pull requests over a tracked repo.
    h.state_mut().toggle_tracked(&account_id, "acme/relay");
    h.state_mut().search.clear();
    for (view, name) in [
        (View::Issues, "issues.png"),
        (View::PullRequests, "pull-requests.png"),
    ] {
        h.state_mut().view = view;
        h.run();
        let frame = h.render().expect("render tracked items view");
        maybe_save(&frame, name);
    }

    // Last updates page for tracked repositories.
    h.state_mut().view = View::LastUpdates;
    h.run();
    let updates_img = h.render().expect("render last updates view");
    maybe_save(&updates_img, "last-updates.png");

    // Repository list sorted by stars.
    h.state_mut().repo_sort = jigit::ui::repos::RepoSort::Stars;
    h.state_mut().view = View::Repositories;
    h.run();
    let repos_sorted_img = h.render().expect("render repositories sorted");
    maybe_save(&repos_sorted_img, "repositories-sorted.png");

    // Forge-wide repository search results (including repositories not owned
    // by any connected account).
    let demo_account_id = h.state_mut().all_accounts()[0].id.clone();
    h.state_mut().search = "player".into();
    h.state_mut().repo_search.query = "player".into();
    h.state_mut().repo_search.searched = true;
    h.state_mut().repo_search.results.push(jigit::model::Repo {
        id: "remote:someone/remote-player".into(),
        account_id: demo_account_id,
        forge: jigit::model::ForgeKind::GITHUB.into(),
        full_name: "someone/remote-player".into(),
        description: Some("Found on GitHub search".into()),
        private: false,
        fork: false,
        upstream: None,
        default_branch: "main".into(),
        language: Some("Rust".into()),
        stars: 120,
        forks: 8,
        open_issues: 2,
        updated_at: None,
        html_url: "https://github.com/someone/remote-player".into(),
        homepage: None,
        topics: Vec::new(),
        archived: false,
        permissions: jigit::model::RepoPermissions::NONE,
    });
    h.run();
    let repos_search_img = h.render().expect("render repository search results");
    maybe_save(&repos_search_img, "repositories-search.png");

    // Dark mode render.
    h.state_mut().config.theme = ThemeMode::Dark;
    h.state_mut().view = View::Dashboard;
    h.run();
    let dark = h.render().expect("render dark dashboard");
    maybe_save(&dark, "dashboard-dark.png");

    for (theme, name) in [
        (ThemeMode::Midnight, "dashboard-midnight.png"),
        (ThemeMode::Nord, "dashboard-nord.png"),
        (ThemeMode::Orchid, "dashboard-orchid.png"),
    ] {
        h.state_mut().config.theme = theme;
        h.run();
        let themed = h.render().expect("render themed dashboard");
        maybe_save(&themed, name);
    }
    h.state_mut().config.theme = ThemeMode::Light;

    // Permission fallback rules for non-demo accounts/repositories.
    let mut viewer = h.state().all_accounts()[0].clone();
    viewer.id = "github:perm-viewer".into();
    viewer.username = "viewer".into();
    let mut foreign = h
        .state()
        .find_repo(&account_id, "acme/relay")
        .expect("demo repo");
    foreign.account_id = viewer.id.clone();
    foreign.full_name = "other/repo".into();
    foreign.permissions = jigit::model::RepoPermissions::NONE;
    h.state_mut().config.accounts.push(viewer);
    h.state_mut().workspaces.insert(
        "github:perm-viewer".into(),
        jigit::model::Workspace {
            repos: vec![foreign.clone()],
            notifications: Vec::new(),
            warnings: Vec::new(),
        },
    );
    let none = h
        .state()
        .repo_permissions("github:perm-viewer", "other/repo");
    assert!(!none.push && !none.triage && !none.admin);
    foreign.permissions = jigit::model::RepoPermissions {
        push: true,
        triage: false,
        admin: false,
    };
    h.state_mut()
        .workspaces
        .get_mut("github:perm-viewer")
        .unwrap()
        .repos = vec![foreign.clone()];
    let push = h
        .state()
        .repo_permissions("github:perm-viewer", "other/repo");
    assert!(push.push && push.triage && !push.admin);
    foreign.permissions = jigit::model::RepoPermissions::NONE;
    foreign.full_name = "viewer/repo".into();
    h.state_mut()
        .workspaces
        .get_mut("github:perm-viewer")
        .unwrap()
        .repos = vec![foreign];
    let own = h
        .state()
        .repo_permissions("github:perm-viewer", "viewer/repo");
    assert!(own.push && own.triage && own.admin);

    // First-launch onboarding screen and the account setup form.
    h.state_mut().config.demo_enabled = false;
    h.state_mut().config.accounts.clear();
    h.state_mut().onboarding_form_open = false;
    h.run();
    let onboarding = h.render().expect("render onboarding");
    maybe_save(&onboarding, "onboarding.png");
    h.state_mut().onboarding_form_open = true;
    h.run();
    let onboarding_form = h.render().expect("render onboarding account form");
    maybe_save(&onboarding_form, "onboarding-form.png");

    drop(h);
    if let Some(dir) = std::env::var_os("JIGIT_CONFIG_DIR") {
        let path = PathBuf::from(dir);
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("jigit-ui-test-"))
        {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}
