@pager @zebra_rs @live
Feature: Real Zebra-RS pager continuation

  Scenario: RC-085 Fetch every page of the real routing table
    Given the local Zebra-RS SSH lab
    When I execute paged Zebra-RS command "show ip route" with 5 PTY rows and max 32 advances
    Then the process succeeds
    And stdout contains "Completion reason: PromptAndIdle"
    And stdout contains "Echo status: Verified"
    And stdout contains "Final prompt matched: true"
    And stdout contains "Session state: Ready"
    And pager advanced at least 1 times
    And command payload has a line starting with "Codes: K - kernel"
    And command payload has a line starting with "K  *> 0.0.0.0/0"
    And command payload has a line starting with "C  *> 127.0.0.0/8"
    And command payload has a line starting with "C  *> 172.17.0.0/16"
    And command payload contains line ":" exactly 0 times
    And command payload contains line "(END)" exactly 0 times
    And command payload contains line "zebra-lab>" exactly 0 times
