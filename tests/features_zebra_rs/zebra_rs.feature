@zebra_rs @live
Feature: Native Zebra-RS 26.12.4 via the local SSH lab

  Scenario: RC-074 Routing table is framed using the native prompt
    Given the local Zebra-RS SSH lab
    When I execute Zebra-RS command "show ip route" with 80 PTY rows
    Then the process succeeds
    And SSH authentication succeeded
    And stdout contains "Discovered prompt: zebra-lab>"
    And stdout contains "Completion reason: PromptAndIdle"
    And stdout contains "Echo status: Verified"
    And stdout contains "Final prompt matched: true"
    And stdout contains "Session state: Ready"
    And command payload has a line starting with "Codes: K - kernel"
    And command payload contains line "show ip route" exactly 0 times
    And command payload contains line "zebra-lab>" exactly 0 times

  Scenario: RC-075 Native CLI rejection is identified without losing framing
    Given the local Zebra-RS SSH lab
    When I execute Zebra-RS command "show invalid-command" with 80 PTY rows
    Then the process succeeds
    And stdout contains "Completion reason: PromptAndIdle"
    And stdout contains "Session state: Ready"
    And command payload contains line "% No such command: show invalid-command" exactly 1 times
    And stderr contains "Device CLI error: % No such command: show invalid-command"

  Scenario: RC-076 Active pager causes a controlled deadline
    Given the local Zebra-RS SSH lab
    When I execute Zebra-RS command "show ip route" with 5 PTY rows
    Then the process fails
    And stdout contains "Completion reason: DeadlineExceeded"
    And stdout contains "Echo status: Verified"
    And stdout contains "Final prompt matched: false"
    And stdout contains "Session state: NeedsResync"
    And command payload contains line ":" exactly 1 times
