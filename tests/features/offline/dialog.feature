@dialog @mock
Feature: Explicit interactive command dialogs

  Scenario: RC-130 Ordered fragmented prompts and redacted secret echo
    Given the embedded dialog fixture suite
    When I run the dialog case "sequence"
    Then the dialog contract holds

  Scenario: RC-131 Public confirmation returns command output
    Given the embedded dialog fixture suite
    When I run the dialog case "public"
    Then the dialog contract holds

  Scenario: RC-132 Repeated password challenge never retries
    Given the embedded dialog fixture suite
    When I run the dialog case "repeat"
    Then the dialog contract holds

  Scenario: RC-133 Out-of-order challenge is rejected
    Given the embedded dialog fixture suite
    When I run the dialog case "wrong order"
    Then the dialog contract holds

  Scenario: RC-134 Unverified command echo blocks responses
    Given the embedded dialog fixture suite
    When I run the dialog case "echo gate"
    Then the dialog contract holds

  Scenario: RC-135 Final CLI prompt before all replies is rejected
    Given the embedded dialog fixture suite
    When I run the dialog case "missing step"
    Then the dialog contract holds

  Scenario: RC-136 Unknown challenge reaches absolute deadline
    Given the embedded dialog fixture suite
    When I run the dialog case "unknown deadline"
    Then the dialog contract holds

  Scenario: RC-137 Interactive jump confirms target and restores parent
    Given the embedded dialog fixture suite
    When I run the dialog case "jump"
    Then the dialog contract holds

  Scenario: RC-138 Validate options and responses before sending commands
    Given the embedded dialog fixture suite
    When I run the dialog case "invalid"
    Then the dialog contract holds

  Scenario: RC-139 Failed interactive jump does not publish target context
    Given the embedded dialog fixture suite
    When I run the dialog case "jump failure"
    Then the dialog contract holds

  Scenario: RC-140 Cancellation invalidates an in-flight dialog
    Given the embedded dialog fixture suite
    When I run the dialog case "cancel"
    Then the dialog contract holds
