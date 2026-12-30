@terminal
Feature: Incremental terminal normalization
  Scenario Outline: RC-020 Preserve text and raw bytes across arbitrary chunks (<fixture>)
    Given terminal fixture "<fixture>"
    When I normalize the fixture in chunks of <size> bytes
    Then the normalized terminal output matches the fixture
    And the raw terminal bytes remain unchanged

    Examples:
      | fixture    | size |
      | bash       | 1    |
      | overwrite  | 2    |
      | backspace  | 1    |
      | utf8       | 1    |
      | osc        | 3    |
      | color      | 2    |
      | cursor     | 1    |
      | tab        | 1    |
      | crlf       | 1    |
      | incomplete | 2    |
      | invalid    | 1    |
