@mock @ssh
Feature: Embedded SSH fixture (no external device)

  @authentication @smoke
  Scenario: RC-011 Ephemeral mock key grants login
    Given an embedded SSH mock server
    When I execute "whoami" with idle timeout 500 ms
    Then the process succeeds
    And SSH authentication succeeded
    And the command echo is present
    And the command output contains line "tester"
    And the final shell prompt is present
    And no SSH password was requested

  @stream
  Scenario: RC-012 Multiple SSH writes reconstruct echo and prompt
    Given an embedded SSH mock server
    When I execute "show version" with idle timeout 500 ms
    Then the process succeeds
    And the command echo is present
    And the command output contains line "Mock OS 1.0"
    And the final shell prompt is present

  @timing
  Scenario: RC-013 Short idle period returns partial mock output
    Given an embedded SSH mock server
    When I execute "show delayed" with idle timeout 500 ms
    Then the process succeeds
    And the capture ended on idle
    And the command output contains line "START"
    And the command output does not contain line "END"
    And the final shell prompt is absent

  @timing
  Scenario: RC-014 Long idle period captures the complete mock response
    Given an embedded SSH mock server
    When I execute "show delayed" with idle timeout 2000 ms
    Then the process succeeds
    And the command output contains line "START"
    And the command output contains line "END"
    And the final shell prompt is present

  @security @negative
  Scenario: RC-015 Mock host key mismatch is rejected
    Given an embedded SSH mock server
    When I connect with an incorrect host fingerprint
    Then the process fails
    And stderr contains "SSH connect or host-key verification failed"
    And SSH authentication did not succeed
