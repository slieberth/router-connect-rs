@command
Feature: Prompt, timing and hybrid command completion over embedded SSH

  Scenario: RC-050 Prompt mode detects a fragmented final prompt
    Given an embedded SSH mock server
    When I execute command "show version" in "prompt" mode with idle 250 ms timeout 4 s echo policy "required" and echo timeout 1000 ms
    Then the process succeeds
    And stdout contains "Completion reason: PromptMatched"
    And stdout contains "Final prompt matched: true"
    And command payload contains line "show version" exactly 0 times
    And command payload contains line "Mock OS 1.0" exactly 1 times
    And command payload contains line "tester@mock:~$ " exactly 0 times

  Scenario: RC-051 Short timing idle completes early without confirming a final prompt
    Given an embedded SSH mock server
    When I execute command "show delayed" in "timing" mode with idle 250 ms timeout 4 s echo policy "required" and echo timeout 1000 ms
    Then the process succeeds
    And stdout contains "Completion reason: Idle"
    And stdout contains "Final prompt matched: false"
    And stdout contains "Session state: NeedsResync"
    And command payload contains line "START" exactly 1 times
    And command payload contains line "END" exactly 0 times

  Scenario: RC-052 Long timing idle captures the complete delayed response
    Given an embedded SSH mock server
    When I execute command "show delayed" in "timing" mode with idle 1500 ms timeout 5 s echo policy "required" and echo timeout 1000 ms
    Then the process succeeds
    And stdout contains "Completion reason: Idle"
    And stdout contains "Final prompt matched: true"
    And stdout contains "Session state: Ready"
    And command payload contains line "START" exactly 1 times
    And command payload contains line "END" exactly 1 times

  Scenario: RC-053 Hybrid waits across a long pause without ending on idle alone
    Given an embedded SSH mock server
    When I execute command "show delayed" in "hybrid" mode with idle 250 ms timeout 4 s echo policy "required" and echo timeout 1000 ms
    Then the process succeeds
    And stdout contains "Completion reason: PromptAndIdle"
    And stdout contains "Session state: Ready"
    And command payload contains line "START" exactly 1 times
    And command payload contains line "END" exactly 1 times

  Scenario: RC-054 Hybrid ignores a transient exact prompt and preserves its historical line
    Given an embedded SSH mock server
    When I execute command "show falseprompt" in "hybrid" mode with idle 250 ms timeout 4 s echo policy "required" and echo timeout 1000 ms
    Then the process succeeds
    And stdout contains "Completion reason: PromptAndIdle"
    And command payload contains line "tester@mock:~$ " exactly 1 times
    And command payload contains line "STILL RUNNING" exactly 1 times

  Scenario: RC-055 Missing final prompt reaches the command deadline
    Given an embedded SSH mock server
    When I execute command "show neverprompt" in "hybrid" mode with idle 250 ms timeout 1 s echo policy "required" and echo timeout 1000 ms
    Then the process fails
    And stdout contains "Completion reason: DeadlineExceeded"
    And stdout contains "Session state: NeedsResync"
    And command payload contains line "PARTIAL" exactly 1 times

  Scenario: RC-056 Required echo timeout rejects completion
    Given an embedded SSH mock server
    When I execute command "show slowecho" in "hybrid" mode with idle 250 ms timeout 4 s echo policy "required" and echo timeout 100 ms
    Then the process fails
    And stdout contains "Completion reason: EchoRejected"
    And stdout contains "Echo status: TimedOut"
    And stdout contains "Session state: NeedsResync"

  Scenario: RC-057 Optional echo preserves payload and permits hybrid completion
    Given an embedded SSH mock server
    When I execute command "show noecho" in "hybrid" mode with idle 250 ms timeout 4 s echo policy "optional" and echo timeout 1000 ms
    Then the process succeeds
    And stdout contains "Completion reason: PromptAndIdle"
    And stdout contains "Echo status: FirstLineMismatch"
    And command payload contains line "DATA WITHOUT ECHO" exactly 1 times
    And command payload contains line "show noecho" exactly 1 times

  Scenario: RC-058 No received data does not satisfy timing completion
    Given an embedded SSH mock server
    When I execute command "show silent" in "timing" mode with idle 250 ms timeout 1 s echo policy "disabled" and echo timeout 1000 ms
    Then the process fails
    And stdout contains "Completion reason: DeadlineExceeded"
    And stdout contains "0 raw bytes"
