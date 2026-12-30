@concurrent @mock
Feature: Bounded asynchronous device sessions

  Scenario: RC-110 Independent device results preserve input and command order
    Given the embedded concurrent SSH fixture suite
    When I run the concurrent session case "ordered results"
    Then the concurrent session contract holds

  Scenario: RC-111 Two active SSH sessions overlap while queued work is cancelled
    Given the embedded concurrent SSH fixture suite
    When I run the concurrent session case "bounded cancellation"
    Then the concurrent session contract holds

  Scenario: RC-112 Authentication, framing and device errors are isolated
    Given the embedded concurrent SSH fixture suite
    When I run the concurrent session case "failure isolation"
    Then the concurrent session contract holds

  Scenario: RC-113 Session deadline preserves completed command results
    Given the embedded concurrent SSH fixture suite
    When I run the concurrent session case "session deadline"
    Then the concurrent session contract holds

  Scenario: RC-114 Queued jobs obtain their own full session budget
    Given the embedded concurrent SSH fixture suite
    When I run the concurrent session case "queued budget"
    Then the concurrent session contract holds

  Scenario: RC-115 Jump and pager operations remain isolated across sessions
    Given the embedded concurrent SSH fixture suite
    When I run the concurrent session case "jump and pager"
    Then the concurrent session contract holds

  Scenario: RC-116 Invalid and pre-cancelled jobs do not connect
    Given the embedded concurrent SSH fixture suite
    When I run the concurrent session case "validation and pre-cancel"
    Then the concurrent session contract holds
