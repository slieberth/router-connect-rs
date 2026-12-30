@mode @zebra_rs @live
Feature: Native Zebra-RS mode round trip on one real SSH connection

  Scenario: RC-094 Enter configuration mode, show candidate, and return
    Given the local Zebra-RS SSH lab
    When I execute a Zebra-RS configuration mode cycle
    Then the process succeeds
    And SSH authentication succeeded
    And stdout contains "Mode transition: zebra-lab> -> zebra-lab#"
    And stdout contains "Mode transition confirmed kind: NetworkConfiguration"
    And stdout contains "Mode transition: zebra-lab# -> zebra-lab>"
    And stdout contains "Mode transition confirmed kind: NetworkUser"
    And stdout contains "Mode transition session state: Ready"
    And stdout contains "Completion reason: PromptAndIdle"
    And stdout contains "Echo status: Verified"
