@persistent @mock
Feature: Named persistent device sessions

  Scenario: RC-120 Reuse, serialize one PTY and overlap independent PTYs
    Given the embedded persistent SSH fixture suite
    When I run the persistent session case "reuse and serialization"
    Then the persistent session contract holds

  Scenario: RC-121 Registry capacity and idle expiration
    Given the embedded persistent SSH fixture suite
    When I run the persistent session case "idle capacity"
    Then the persistent session contract holds

  Scenario: RC-122 Failed framing requires explicit reconnect
    Given the embedded persistent SSH fixture suite
    When I run the persistent session case "invalidation reconnect"
    Then the persistent session contract holds

  Scenario: RC-123 Unsolicited data prevents unsafe reuse
    Given the embedded persistent SSH fixture suite
    When I run the persistent session case "unsolicited data"
    Then the persistent session contract holds

  Scenario: RC-124 Preserve nested jump and configuration contexts
    Given the embedded persistent SSH fixture suite
    When I run the persistent session case "jump mode"
    Then the persistent session contract holds

  Scenario: RC-125 Preserve pager output and distinguish framed CLI rejection
    Given the embedded persistent SSH fixture suite
    When I run the persistent session case "pager and rejection"
    Then the persistent session contract holds
