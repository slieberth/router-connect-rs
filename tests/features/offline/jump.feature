@jump @mock
Feature: Interactive jump host and verified session context management

  Scenario: RC-100 Enter Zebra-RS and return to the Linux jump host
    Given a vendor SSH fixture "jump"
    When I run jump command "jump zebra" expecting "zebra-lab>" and return with "exit"
    Then the process succeeds
    And stdout contains "Active vendor: zebra-rs"
    And stdout contains "Confirmed context prompt: zebra-lab>"
    And stdout contains "Context depth: 2"
    And stdout contains "K  *> 0.0.0.0/0"
    And stdout contains "Active vendor: linux"
    And stdout contains "Confirmed context prompt: tester@mock:~$"
    And stdout contains "Context depth: 1"
    And mock command sequence equals "|jump zebra||show ip route|exit|"

  Scenario: RC-101 Password challenge is not answered or probed
    Given a vendor SSH fixture "jump"
    When I run jump command "jump password" expecting "zebra-lab>" and return with "exit"
    Then the process fails
    And stdout contains "Context transition completion: DeadlineExceeded"
    And stdout contains "Context session state: NeedsResync"
    And stdout contains "Context depth: 1"
    And mock command sequence equals "|jump password"

  Scenario: RC-102 Unknown host-key challenge is not accepted
    Given a vendor SSH fixture "jump"
    When I run jump command "jump hostkey" expecting "zebra-lab>" and return with "exit"
    Then the process fails
    And stdout contains "Context session state: NeedsResync"
    And mock command sequence equals "|jump hostkey"

  Scenario: RC-103 Wrong target prompt is not adopted
    Given a vendor SSH fixture "jump"
    When I run jump command "jump wrong" expecting "zebra-lab>" and return with "exit"
    Then the process fails
    And stdout contains "Context transition completion: DeadlineExceeded"
    And stdout contains "Context depth: 1"
    And mock command sequence equals "|jump wrong"

  Scenario: RC-104 Wrong return prompt leaves the target context unconfirmed
    Given a vendor SSH fixture "jump"
    When I run jump command "jump zebra" expecting "zebra-lab>" and return with "wrong return"
    Then the process fails
    And stdout contains "Context depth: 2"
    And stdout contains "Context session state: NeedsResync"
    And mock command sequence equals "|jump zebra||show ip route|wrong return"

  Scenario: RC-105 A changed prompt during the independent probe invalidates a jump
    Given a vendor SSH fixture "jump"
    When I run jump command "jump unstable" expecting "unstable#" and return with "exit"
    Then the process fails
    And stdout contains "Context transition outcome: ConfirmationFailed"
    And stdout contains "Context session state: NeedsResync"
    And stdout contains "Context depth: 1"
    And mock command sequence equals "|jump unstable|"
