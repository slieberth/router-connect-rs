@release @mock
Feature: Release hardening contracts

  Scenario: RC-150 Reject invalid connection settings before network access
    Given the embedded release fixture suite
    When I run the release case "config"
    Then the release contract holds

  Scenario: RC-151 Reject overflowing and zero write deadlines without sending bytes
    Given the embedded release fixture suite
    When I run the release case "deadlines"
    Then the release contract holds

  Scenario: RC-152 Preserve early shell data before request acknowledgement
    Given the embedded release fixture suite
    When I run the release case "startup"
    Then the release contract holds

  Scenario: RC-153 Enforce capture limits and invalidate the session
    Given the embedded release fixture suite
    When I run the release case "capture"
    Then the release contract holds

  Scenario: RC-154 Device errors have opt-in strict process exit status
    Given the embedded release fixture suite
    When I run the release case "strict"
    Then the release contract holds

  Scenario: RC-155 Canonical exact prompt identities and jump targets
    Given the embedded release fixture suite
    When I run the release case "canonical"
    Then the release contract holds

  Scenario: RC-156 Invalid replacement keeps original session
    Given the embedded release fixture suite
    When I run the release case "reconnect"
    Then the release contract holds
