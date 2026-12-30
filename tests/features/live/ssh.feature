@live @ssh
Feature: SSH transport on the local Linux lab

  @authentication @smoke
  Scenario: RC-004 Public key login and command execution
    Given the local SSH test account
    When I execute "whoami" with idle timeout 2000 ms
    Then the process succeeds
    And SSH authentication succeeded
    And the command echo is present
    And the command output contains line "tester"
    And the final shell prompt is present

  @timing
  Scenario: RC-005 Continuous output resets the idle timer
    Given the local SSH test account
    When I execute "for i in 1 2 3 4 5; do echo Line $i; sleep 1; done" with idle timeout 2000 ms
    Then the process succeeds
    And the command output contains line "Line 1"
    And the command output contains line "Line 2"
    And the command output contains line "Line 3"
    And the command output contains line "Line 4"
    And the command output contains line "Line 5"
    And the final shell prompt is present

  @timing
  Scenario: RC-006 A short idle timeout can return incomplete output
    Given the local SSH test account
    When I execute "echo START; sleep 4; echo END" with idle timeout 2000 ms
    Then the process succeeds
    And the capture ended on idle
    And the command output contains line "START"
    And the command output does not contain line "END"
    And the final shell prompt is absent

  @timing
  Scenario: RC-007 A longer idle timeout captures delayed output
    Given the local SSH test account
    When I execute "echo START; sleep 4; echo END" with idle timeout 5000 ms
    Then the process succeeds
    And the command output contains line "START"
    And the command output contains line "END"
    And the final shell prompt is present

  @stream
  Scenario: RC-008 A command with no payload still returns a prompt
    Given the local SSH test account
    When I execute "true" with idle timeout 2000 ms
    Then the process succeeds
    And the command echo is present
    And the final shell prompt is present
    And the command payload is empty

  @security @negative
  Scenario: RC-009 An invalid host fingerprint is rejected
    Given the local SSH test account
    When I connect with an incorrect host fingerprint
    Then the process fails
    And stderr contains "SSH connect or host-key verification failed"
    And SSH authentication did not succeed

  @security @negative
  Scenario: RC-010 Missing private key fails without password fallback
    Given the local SSH test account
    When I connect with a missing private key
    Then the process fails
    And stderr contains "cannot load private key"
    And SSH authentication did not succeed
    And no SSH password was requested
