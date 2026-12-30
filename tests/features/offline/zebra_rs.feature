@vendor @zebra_rs @mock
Feature: Native Zebra-RS vendor driver against embedded SSH

  Scenario: RC-070 Native operational prompt and complete routing table
    Given a vendor SSH fixture "zebra-rs"
    When I execute Zebra-RS command "show ip route" with 80 PTY rows
    Then the process succeeds
    And stdout contains "Discovered prompt: zebra-lab>"
    And stdout contains "Completion reason: PromptAndIdle"
    And stdout contains "Echo status: Verified"
    And stdout contains "Final prompt matched: true"
    And stdout contains "Session state: Ready"
    And command payload has a line starting with "K  *> 0.0.0.0/0"
    And command payload contains line "show ip route" exactly 0 times
    And command payload contains line "zebra-lab>" exactly 0 times
    And mock command "show ip route" was sent

  Scenario: RC-071 Device errors remain distinct from framing and readiness
    Given a vendor SSH fixture "zebra-rs"
    When I execute Zebra-RS command "show invalid-command" with 80 PTY rows
    Then the process succeeds
    And stdout contains "Completion reason: PromptAndIdle"
    And stdout contains "Session state: Ready"
    And command payload contains line "% No such command: show invalid-command" exactly 1 times
    And stderr contains "Device CLI error: % No such command: show invalid-command"

  Scenario: RC-072 Small PTY stops on pager without declaring the session ready
    Given a vendor SSH fixture "zebra-rs"
    When I execute Zebra-RS command "show ip route" with 5 PTY rows
    Then the process fails
    And stdout contains "Completion reason: DeadlineExceeded"
    And stdout contains "Echo status: Verified"
    And stdout contains "Final prompt matched: false"
    And stdout contains "Session state: NeedsResync"
    And command payload contains line ":" exactly 1 times
    And mock command "show ip route" was sent

  Scenario: RC-073 Unverified pager disable fails closed
    Given a vendor SSH fixture "zebra-rs"
    When I execute vendor "zebra-rs" with preparation enabled and columns 200
    Then the process fails
    And stderr contains "Zebra-RS pager disable is not verified"
    And mock command "show vendor status" was not sent
    And mock command "set cli screen-length 0" was not sent
    And mock command "no terminal paginate" was not sent
