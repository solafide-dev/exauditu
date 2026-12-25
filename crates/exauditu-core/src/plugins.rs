//! The list of plugins. To add one, add its crate and a line here.

use exauditu_plugin::Plugin;

/// Every plugin in this build, with its usual settings.
pub fn built_in() -> Vec<Box<dyn Plugin>> {
    vec![
        Box::new(exauditu_plugin_bible::BiblePlugin::default()),
        Box::new(exauditu_plugin_phrases::PhrasesPlugin::default()),
    ]
}
