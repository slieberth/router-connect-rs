@pager @zebra_rs @mock
Feature: Bounded opt-in native Zebra-RS pager interaction

  Scenario: RC-080 Pager enabled on a large terminal is a no-op
    Given a vendor SSH fixture "zebra-rs"
    When I execute paged Zebra-RS command "show ip route" with 80 PTY rows and max 32 advances
    Then the process succeeds
    And stdout contains "Completion reason: PromptAndIdle"
    And stdout contains "Pager advances: 0"
    And stdout contains "Pager quits: 0"
    And pager sent 0 spaces and 0 quits

  Scenario: RC-081 Fragmented pager markers result in complete ordered output
    Given a vendor SSH fixture "zebra-rs"
    When I execute paged Zebra-RS command "show ip route" with 5 PTY rows and max 32 advances
    Then the process succeeds
    And stdout contains "Completion reason: PromptAndIdle"
    And stdout contains "Session state: Ready"
    And stdout contains "Pager advances: 2"
    And stdout contains "Pager quits: 1"
    And command payload contains line "PAGE ONE" exactly 1 times
    And command payload contains line "PAGE TWO" exactly 1 times
    And command payload contains line "PAGE THREE" exactly 1 times
    And command payload contains line ":" exactly 0 times
    And command payload contains line "(END)" exactly 0 times
    And pager sent 2 spaces and 1 quits

  Scenario: RC-082 Page limit retains partial output and prevents session reuse
    Given a vendor SSH fixture "zebra-rs"
    When I execute paged Zebra-RS command "show ip route" with 5 PTY rows and max 1 advances
    Then the process fails
    And stdout contains "Completion reason: PagerLimitExceeded"
    And stdout contains "Session state: NeedsResync"
    And command payload contains line "PAGE TWO" exactly 1 times
    And command payload contains line "PAGE THREE" exactly 0 times
    And pager sent 1 spaces and 0 quits

  Scenario: RC-083 Ordinary colon is not a pager prompt
    Given a vendor SSH fixture "zebra-rs"
    When I execute paged Zebra-RS command "show literal-colon" with 5 PTY rows and max 32 advances
    Then the process succeeds
    And stdout contains "Pager advances: 0"
    And stdout contains "Pager quits: 0"
    And command payload contains line ":" exactly 1 times
    And command payload contains line "AFTER COLON" exactly 1 times
    And pager sent 0 spaces and 0 quits

  Scenario: RC-084 Transient END marker must not receive a late quit
    Given a vendor SSH fixture "zebra-rs"
    When I execute paged Zebra-RS command "show auto-end" with 5 PTY rows and max 32 advances
    Then the process succeeds
    And stdout contains "Pager advances: 0"
    And stdout contains "Pager quits: 0"
    And command payload contains line "DATA" exactly 1 times
    And pager sent 0 spaces and 0 quits
