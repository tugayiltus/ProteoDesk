//! The names under which the macOS services are installed.
//!
//! It has no macOS types, so that the test run on Linux checks it as well.

use crate::identity::{APPLICATION_ID, PRODUCT_NAME};

const DEFAULT_FULL_NAME: &str = "io.github.tugayiltus.ProteoDesk";
const DEFAULT_LOWERCASE_NAME: &str = "proteodesk";

/// The settings folder has the same name, see `Config::path`.
pub(crate) fn full_name(organization: &str, app_name: &str) -> String {
    format!("{organization}.{app_name}")
}

pub(crate) struct ServiceNames {
    app_name: String,
    full_name: String,
    bundle_id: String,
}

impl ServiceNames {
    pub(crate) fn new(app_name: String, full_name: String, bundle_id: Option<String>) -> Self {
        Self {
            app_name,
            full_name,
            bundle_id: bundle_id.unwrap_or_else(|| APPLICATION_ID.to_owned()),
        }
    }

    pub(crate) fn daemon_label(&self) -> String {
        format!("{}_service", self.full_name)
    }

    pub(crate) fn agent_label(&self) -> String {
        format!("{}_server", self.full_name)
    }

    pub(crate) fn daemon_plist(&self) -> String {
        format!("/Library/LaunchDaemons/{}.plist", self.daemon_label())
    }

    pub(crate) fn agent_plist(&self) -> String {
        format!("/Library/LaunchAgents/{}.plist", self.agent_label())
    }

    /// Puts the names of this client into a file of `privileges_scripts`, which has those of ProteoDesk.
    /// One pass, because an own name may contain a name that is replaced.
    pub(crate) fn render(&self, template: &str) -> String {
        let lowercase_name = self.app_name.to_lowercase();
        let names = [
            (DEFAULT_FULL_NAME, self.full_name.as_str()),
            (APPLICATION_ID, self.bundle_id.as_str()),
            (PRODUCT_NAME, self.app_name.as_str()),
            (DEFAULT_LOWERCASE_NAME, lowercase_name.as_str()),
        ];
        let mut rendered = String::with_capacity(template.len());
        let mut rest = template;
        while let Some(next) = rest.chars().next() {
            if let Some((name, own)) = names.iter().find(|(name, _)| rest.starts_with(name)) {
                rendered.push_str(own);
                rest = &rest[name.len()..];
            } else {
                rendered.push(next);
                rest = &rest[next.len_utf8()..];
            }
        }
        rendered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORGANIZATION: &str = "io.github.tugayiltus";
    const INSTALL: &str = include_str!("privileges_scripts/install.scpt");
    const UPDATE: &str = include_str!("privileges_scripts/update.scpt");
    const UNINSTALL: &str = include_str!("privileges_scripts/uninstall.scpt");
    const DAEMON: &str = include_str!("privileges_scripts/daemon.plist");
    const AGENT: &str = include_str!("privileges_scripts/agent.plist");

    fn names(app_name: &str, bundle_id: Option<&str>) -> ServiceNames {
        ServiceNames::new(
            app_name.to_owned(),
            full_name(ORGANIZATION, app_name),
            bundle_id.map(str::to_owned),
        )
    }

    fn check(app_name: &str, bundle_id: &str) {
        let names = names(app_name, Some(bundle_id));
        let full_name = format!("{ORGANIZATION}.{app_name}");
        for template in [INSTALL, UPDATE, UNINSTALL, DAEMON, AGENT] {
            let text = names.render(template);
            assert!(text.contains(&full_name), "{text}");
            let lowercase = text.to_lowercase();
            assert!(!lowercase.contains("carriez"), "{text}");
            assert!(!lowercase.contains("rustdesk"), "{text}");
            if app_name != PRODUCT_NAME {
                let own_names = text.replace(app_name, "").replace(bundle_id, "");
                assert!(
                    !own_names.to_lowercase().contains("proteodesk"),
                    "{own_names}"
                );
            }
        }

        let (daemon, agent) = (names.daemon_plist(), names.agent_plist());
        let (daemon_label, agent_label) = (names.daemon_label(), names.agent_label());
        assert_eq!(
            daemon,
            format!("/Library/LaunchDaemons/{full_name}_service.plist")
        );
        assert_eq!(
            agent,
            format!("/Library/LaunchAgents/{full_name}_server.plist")
        );
        for (template, label) in [(DAEMON, &daemon_label), (AGENT, &agent_label)] {
            let text = names.render(template);
            assert!(text.contains(&format!("<string>{label}</string>")));
            assert!(text.contains(&format!("<string>{bundle_id}</string>")));
            assert!(text.contains(&format!("/Applications/{app_name}.app/Contents/MacOS/")));
        }
        for template in [INSTALL, UPDATE, UNINSTALL] {
            let text = names.render(template);
            assert!(text.contains(&daemon) && text.contains(&agent), "{text}");
        }

        let install = names.render(INSTALL);
        assert!(install.contains(&format!("system/{daemon_label} ")));
        assert!(install.contains(&format!("\"/Library/Preferences/{full_name}/\"")));
        assert!(install.contains(&format!("/var/root/Library/Preferences/{full_name}/;")));
        assert!(install.contains(&format!("\"{app_name}.toml\"")));
        assert!(names
            .render(UPDATE)
            .contains(&format!("set daemon_label to \"{daemon_label}\"")));
    }

    #[test]
    fn scripts_and_plists_have_the_name_of_this_client() {
        check(PRODUCT_NAME, APPLICATION_ID);
        check("AcmeDesk", "org.example.acme");
    }

    #[test]
    fn an_own_name_may_contain_the_default_one() {
        let names = names("MyProteoDesk", Some("org.example.proteodesk-custom"));
        assert_eq!(
            names.render("ProteoDesk proteodesk io.github.tugayiltus.ProteoDesk_server io.github.tugayiltus.proteodesk"),
            "MyProteoDesk myproteodesk io.github.tugayiltus.MyProteoDesk_server org.example.proteodesk-custom"
        );
    }

    #[test]
    fn a_program_without_a_bundle_has_the_application_id() {
        assert_eq!(
            names("AcmeDesk", None).render(APPLICATION_ID),
            APPLICATION_ID
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_settings_folder_has_the_full_name() {
        crate::identity::init();
        let folder = hbb_common::config::Config::path("");
        assert!(folder.ends_with(crate::common::get_full_name()));
    }
}
