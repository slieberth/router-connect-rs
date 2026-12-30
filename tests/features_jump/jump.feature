@jump @jump_live @live
Feature: Real Linux to Zebra-RS SSH jump host

  Scenario: RC-106 Execute a routing command and restore the original Linux context
    Given the local Linux to Zebra-RS SSH jump lab
    When I execute the real Zebra-RS jump round trip
    Then the process succeeds
    And SSH authentication succeeded
    And no SSH password was requested
    And stdout contains "Completion reason: PromptAndIdle"
    And stdout contains "Echo status: Verified"
    And stdout contains "Final prompt matched: true"
    And stdout contains "Session state: Ready"
    And the nested routing payload is complete and clean
    And the real jump and return are confirmed in order
