@offline @cli
Feature: Router-connect CLI contract

  Scenario: RC-001 CLI exposes both authentication modes
    Given the router-connect executable
    When I request help
    Then the process succeeds
    And stdout contains "--key <FILE>"
    And stdout contains "--key-passphrase"
    And stdout contains "--fingerprint"

  Scenario: RC-002 CLI exposes its version
    Given the router-connect executable
    When I request the version
    Then the process succeeds
    And stdout contains "router-connect"

  Scenario: RC-003 A key passphrase requires a key file
    Given the router-connect executable
    When I request a key passphrase without a key
    Then the process fails
    And stderr contains "--key"
