@mode @zebra_rs @mock
Feature: Explicit mode transitions and confirmed prompt renegotiation

  Scenario: RC-090 Enter configuration mode and return to operational mode
    Given a vendor SSH fixture "zebra-rs"
    When I execute a Zebra-RS configuration mode cycle
    Then the process succeeds
    And stdout contains "Mode transition: zebra-lab> -> zebra-lab#"
    And stdout contains "Mode transition confirmed kind: NetworkConfiguration"
    And stdout contains "Mode transition: zebra-lab# -> zebra-lab>"
    And stdout contains "Mode transition confirmed kind: NetworkUser"
    And stdout contains "Mode transition session state: Ready"
    And mock command "configure" was sent
    And mock command "show" was sent
    And mock command "exit" was sent

  Scenario: RC-091 Rejected transition must not execute application command
    Given a vendor SSH fixture "zebra-rejected"
    When I execute a Zebra-RS configuration mode cycle
    Then the process fails
    And stdout contains "Mode transition outcome: CommandFailed"
    And stdout contains "Mode transition command completion: TransitionRejected"
    And stdout contains "Mode transition session state: NeedsResync"
    And mock command "show" was not sent
    And mock command "exit" was not sent

  Scenario: RC-092 Unexpected prompt during confirmation is not adopted
    Given a vendor SSH fixture "zebra-unstable"
    When I execute a Zebra-RS configuration mode cycle
    Then the process fails
    And stdout contains "Mode transition outcome: ConfirmationFailed"
    And stdout contains "Mode transition session state: NeedsResync"
    And mock command "show" was not sent
    And mock command "exit" was not sent

  Scenario: RC-093 Transient target followed by another host is not adopted
    Given a vendor SSH fixture "zebra-wrong-host"
    When I execute a Zebra-RS configuration mode cycle
    Then the process fails
    And stdout contains "Mode transition outcome: CommandFailed"
    And stdout contains "Mode transition command completion: DeadlineExceeded"
    And stdout contains "Mode transition session state: NeedsResync"
    And mock command "show" was not sent
    And mock command "exit" was not sent
