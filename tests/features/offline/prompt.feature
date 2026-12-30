@prompt
Feature: Prompt discovery and exact prompt detection over embedded SSH

  Scenario: RC-030 Discover Linux prompt using an independent blank-line probe
    Given an embedded SSH mock server
    When I discover the prompt using "linux"
    Then the learned prompt is "tester@mock:~$"
    And a fresh probe confirmed the prompt
    And active line "different@mock:~$" is not a detected prompt
    And active line "tester@mock:~$ whoami" is not a detected prompt
    And a completed output line containing the prompt is not a match

  Scenario: RC-031 Rediscover after a mock jump and return on the same SSH session
    Given an embedded SSH mock server
    When I discover the prompt using "linux"
    Then the learned prompt is "tester@mock:~$"
    When I send mock transition "jump mock-router"
    Then no prompt is learned
    When I discover the prompt using "network-cli"
    Then the learned prompt is "edge01#"
    And a fresh probe confirmed the prompt
    And active line "tester@mock:~$" is not a detected prompt
    And active line "edge01(config)#" is not a detected prompt
    When I send mock transition "exit"
    When I discover the prompt using "linux"
    Then the learned prompt is "tester@mock:~$"
    And active line "edge01#" is not a detected prompt

  Scenario: RC-032 Reject a changed prompt during confirmation
    Given an embedded SSH mock server
    When I discover the prompt using "linux"
    Then the learned prompt is "tester@mock:~$"
    When I send mock transition "jump unstable"
    When I discover the prompt using "network-cli"
    Then prompt discovery fails with "prompt changed during discovery"
    And no prompt is learned

  Scenario: RC-033 Incorrect profile expires without learning a prompt
    Given an embedded SSH mock server
    When I discover the prompt using "network-cli"
    Then prompt discovery fails with "deadline exceeded"
    And no prompt is learned

  Scenario: RC-034 CLI exposes opt-in prompt discovery
    Given an embedded SSH mock server
    When I request Linux prompt discovery via the CLI
    Then the process succeeds
    And stdout contains "Discovered prompt: tester@mock:~$"
    And stdout contains "Confirmed by independent blank-line probe."
