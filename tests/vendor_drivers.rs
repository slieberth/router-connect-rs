use router_connect_rs::{VendorDriver, PreparationOptions, PreparationKind, PromptKind,
    vendors::{linux::LinuxDriver, eos::EosDriver, ios::IosDriver, junos::JunosDriver,
        frr::FrrDriver, sonic::SonicDriver, network_cli::GenericNetworkDriver}};

#[test]
fn explicit_driver_preparation_plans_are_vendor_specific() {
    let settings = PreparationOptions::default();
    let cases: &[(&dyn VendorDriver, PromptKind, &[&str])] = &[
        (&LinuxDriver, PromptKind::ShellUser, &[]),
        (&SonicDriver, PromptKind::ShellUser, &[]),
        (&EosDriver, PromptKind::NetworkPrivileged, &["terminal length 0"]),
        (&IosDriver, PromptKind::NetworkPrivileged, &["terminal length 0", "terminal width 200"]),
        (&JunosDriver, PromptKind::NetworkUser, &["set cli screen-length 0", "set cli screen-width 200"]),
        (&FrrDriver, PromptKind::NetworkPrivileged, &["no terminal paginate"]),
    ];
    for (driver, kind, expected) in cases {
        let plan = driver.preparation_plan(*kind, settings).unwrap();
        assert_eq!(plan.iter().map(|s| s.command.as_str()).collect::<Vec<_>>().as_slice(), *expected, "{}", driver.name());
        if !plan.is_empty() { assert_eq!(plan[0].kind, PreparationKind::DisablePaging); }
        if plan.len() > 1 { assert_eq!(plan[1].kind, PreparationKind::TerminalWidth); }
    }
}

#[test]
fn configuration_mode_and_generic_network_grammar_cannot_prepare() {
    for driver in [&EosDriver as &dyn VendorDriver, &IosDriver, &JunosDriver, &FrrDriver] {
        assert!(driver.preparation_plan(PromptKind::NetworkConfiguration, PreparationOptions::default()).is_err());
    }
    assert!(GenericNetworkDriver.preparation_plan(PromptKind::NetworkPrivileged, PreparationOptions::default()).is_err());
    assert!(LinuxDriver.preparation_plan(PromptKind::NetworkPrivileged, PreparationOptions::default()).is_err());
}

#[test]
fn width_limits_and_optional_settings_are_validated_in_the_plan() {
    let opts = PreparationOptions { disable_paging: false, terminal_width: Some(300) };
    let plan = IosDriver.preparation_plan(PromptKind::NetworkUser, opts).unwrap();
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].command, "terminal width 300");
    assert!(IosDriver.preparation_plan(PromptKind::NetworkUser, PreparationOptions { terminal_width: Some(512), ..opts }).is_err());
    assert!(JunosDriver.preparation_plan(PromptKind::NetworkUser, PreparationOptions { terminal_width: Some(1025), ..opts }).is_err());
    assert!(JunosDriver.preparation_plan(PromptKind::NetworkUser, PreparationOptions { terminal_width: Some(0), ..opts }).is_err());
    assert!(EosDriver.preparation_plan(PromptKind::NetworkUser, opts).unwrap().is_empty());
}

#[test]
fn known_cli_errors_are_vendor_specific_and_case_insensitive() {
    assert!(EosDriver.preparation_error("  % Invalid input detected\n").is_some());
    assert!(IosDriver.preparation_error("% Authorization failed.\n").is_some());
    assert!(FrrDriver.preparation_error("% Unknown command\n").is_some());
    assert!(JunosDriver.preparation_error("       ^\nsyntax error.\n").is_some());
    assert!(EosDriver.preparation_error("Pagination disabled.\n").is_none());
    assert!(LinuxDriver.preparation_error("syntax error").is_none());
}

#[test]
fn vendor_profiles_preserve_prompt_grammar() {
    assert_eq!(EosDriver.prompt_profile().classify("edge01#"), Some(PromptKind::NetworkPrivileged));
    assert_eq!(JunosDriver.prompt_profile().classify("operator@mx1>"), Some(PromptKind::NetworkUser));
    assert_eq!(SonicDriver.prompt_profile().classify("admin@sonic:~$"), Some(PromptKind::ShellUser));
    assert_eq!(FrrDriver.prompt_profile().classify("frr01(config-router)#"), Some(PromptKind::NetworkConfiguration));
}

#[test]
fn zebra_rs_distinguishes_operational_and_configuration_prompts() {
    use router_connect_rs::vendors::zebra_rs::ZebraRsDriver;
    let profile = ZebraRsDriver.prompt_profile();
    assert_eq!(profile.classify("zebra-lab>"), Some(PromptKind::NetworkUser));
    assert_eq!(profile.classify("zebra-lab#"), Some(PromptKind::NetworkConfiguration));
    assert_eq!(profile.classify("e558fb04890f>"), Some(PromptKind::NetworkUser));
    for rejected in ["tester@mx1>", "edge(config)#", "K  *>", ">", ":", "zebra lab>", "a/b#"] {
        assert_eq!(profile.classify(rejected), None, "{rejected}");
    }
}

#[test]
fn zebra_rs_preparation_is_fail_closed_and_error_recognition_is_conservative() {
    use router_connect_rs::vendors::zebra_rs::ZebraRsDriver;
    let opts = PreparationOptions { disable_paging: false, terminal_width: Some(200) };
    assert!(ZebraRsDriver.preparation_plan(PromptKind::NetworkUser, PreparationOptions::default()).is_err());
    assert!(ZebraRsDriver.preparation_plan(PromptKind::NetworkConfiguration, opts).is_err());
    assert!(ZebraRsDriver.preparation_plan(PromptKind::NetworkUser, opts).unwrap().is_empty());
    assert_eq!(ZebraRsDriver.command_error("% No such command: show invalid-command"),
        Some("% No such command: show invalid-command".to_owned()));
    assert!(ZebraRsDriver.command_error("less: command not found").is_some());
    assert!(ZebraRsDriver.command_error("Codes: K - kernel
K  *> default
:").is_none());
    assert!(GenericNetworkDriver.command_error("% No such command: show invalid-command").is_none());
}

#[test]
fn ios_command_errors_recognize_cml_iol_diagnostics() {
    // Observed on Cisco IOL IOS XE 26.02.1 via an authenticated PTY.
    let payload = "          ^\n% Invalid input detected at '^' marker.\n\n";
    assert_eq!(IosDriver.command_error(payload).as_deref(),
        Some("% Invalid input detected at '^' marker."));
    // Additional canonical diagnostic patterns (synthetic regression inputs).
    for diagnostic in [
        "% Incomplete command.",
        "% Ambiguous command: \"show i\"",
        "% Unrecognized command",
        "% Unknown command",
        "% Authorization failed.",
        "% Access denied",
        "% Permission denied",
        "  % INVALID INPUT DETECTED at '^' marker.\r\n",
    ] {
        assert!(IosDriver.command_error(diagnostic).is_some(), "{diagnostic}");
    }
}

#[test]
fn ios_command_error_recognition_does_not_confuse_normal_output_with_rejection() {
    for output in [
        "Cisco IOS Software [IOSXE], Linux Software (X86_64BI_LINUX-ADVENTERPRISEK9-M), Version 26.02.1, RELEASE SOFTWARE (fc3)",
        "Interface    IP-Address    OK? Method Status Protocol\nEthernet0/0  192.0.2.10 YES DHCP up up",
        "  0 input errors, 0 CRC",
        "  error: zero packet drops",
        "%SYS-5-CONFIG_I: Configured from console",
        "description % Invalid input detected",
        "          ^\n",
    ] {
        assert!(IosDriver.command_error(output).is_none(), "{output}");
    }
}

#[test]
fn public_v1_enums_still_support_exhaustive_matches() {
    use router_connect_rs::{AuthMethod, CliMode};
    fn auth_kind(auth: AuthMethod) -> &'static str {
        match auth {
            AuthMethod::Password(_) => "password",
            AuthMethod::PrivateKey { .. } => "key",
        }
    }
    fn mode_kind(mode: CliMode) -> &'static str {
        match mode {
            CliMode::Operational => "operational",
            CliMode::Configuration => "configuration",
        }
    }
    assert_eq!(auth_kind(AuthMethod::Password("fixture".into())), "password");
    assert_eq!(mode_kind(CliMode::Operational), "operational");
    assert_eq!(mode_kind(CliMode::Configuration), "configuration");
}
