@echo
Feature: Command echo verification and removal over embedded SSH

  Scenario: RC-040 Fragmented echo is verified and removed
    Given an embedded SSH mock server
    When I run the echo diagnostic for "show version" with policy "required" layout "bare" and echo timeout 2000 ms
    Then the process succeeds
    And stdout contains "Echo status: Verified"
    And normalized command stream contains line "show version" exactly 0 times
    And normalized command stream contains line "Mock OS 1.0" exactly 1 times

  Scenario: RC-041 A later identical payload line is preserved
    Given an embedded SSH mock server
    When I run the echo diagnostic for "echo repeated" with policy "required" layout "bare" and echo timeout 2000 ms
    Then the process succeeds
    And stdout contains "Echo status: Verified"
    And normalized command stream contains line "echo repeated" exactly 1 times

  Scenario: RC-042 Missing required echo is rejected
    Given an embedded SSH mock server
    When I run the echo diagnostic for "show noecho" with policy "required" layout "bare" and echo timeout 2000 ms
    Then the process fails
    And stdout contains "Echo status: FirstLineMismatch"
    And stderr contains "required command echo not verified"

  Scenario: RC-043 Optional echo preserves payload when no matching echo is present
    Given an embedded SSH mock server
    When I run the echo diagnostic for "show noecho" with policy "optional" layout "bare" and echo timeout 2000 ms
    Then the process succeeds
    And stdout contains "Echo status: FirstLineMismatch"
    And normalized command stream contains line "DATA WITHOUT ECHO" exactly 1 times
    And normalized command stream contains line "show noecho" exactly 1 times

  Scenario: RC-044 Disabled verification preserves an identical first line
    Given an embedded SSH mock server
    When I run the echo diagnostic for "echo repeated" with policy "disabled" layout "bare" and echo timeout 2000 ms
    Then the process succeeds
    And stdout contains "Echo status: Disabled"
    And normalized command stream contains line "echo repeated" exactly 2 times

  Scenario: RC-045 Exact learned prompt prefix is accepted when configured
    Given an embedded SSH mock server
    When I run the echo diagnostic for "show prefixed" with policy "required" layout "prefixed" and echo timeout 2000 ms
    Then the process succeeds
    And stdout contains "Echo status: Verified"
    And normalized command stream contains line "tester@mock:~$ show prefixed" exactly 0 times
    And normalized command stream contains line "PREFIX OK" exactly 1 times

  Scenario: RC-046 Slow echo exceeds the absolute echo deadline
    Given an embedded SSH mock server
    When I run the echo diagnostic for "show slowecho" with policy "required" layout "bare" and echo timeout 100 ms
    Then the process fails
    And stdout contains "Echo status: TimedOut"
    And stderr contains "required command echo not verified"
