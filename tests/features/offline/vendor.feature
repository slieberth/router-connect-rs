@vendor
Feature: Explicit vendor drivers and session-local preparation

  Scenario: RC-060 EOS preparation disables paging before executing a command
    Given a vendor SSH fixture "eos"
    When I execute vendor "eos" with preparation enabled and columns 200
    Then the process succeeds
    And stdout contains "Preparation outcome: Prepared"
    And stdout contains "Preparation steps: 1"
    And mock command "terminal length 0" was sent
    And mock command "terminal width 200" was not sent
    And command payload contains line "PAGING=OFF" exactly 1 times
    And command payload contains line "WIDTH=PTY" exactly 1 times

  Scenario: RC-061 Cisco IOS preparation sets paging and terminal width
    Given a vendor SSH fixture "ios"
    When I execute vendor "ios" with preparation enabled and columns 240
    Then the process succeeds
    And stdout contains "Preparation steps: 2"
    And mock command "terminal length 0" was sent
    And mock command "terminal width 240" was sent
    And command payload contains line "PAGING=OFF" exactly 1 times
    And command payload contains line "WIDTH=240" exactly 1 times

  Scenario: RC-062 Junos preparation uses operational CLI commands
    Given a vendor SSH fixture "junos"
    When I execute vendor "junos" with preparation enabled and columns 200
    Then the process succeeds
    And stdout contains "Preparation steps: 2"
    And mock command "set cli screen-length 0" was sent
    And mock command "set cli screen-width 200" was sent
    And command payload contains line "PAGING=OFF" exactly 1 times
    And command payload contains line "WIDTH=200" exactly 1 times

  Scenario: RC-063 FRR vtysh preparation uses the vtysh pager command
    Given a vendor SSH fixture "frr"
    When I execute vendor "frr" with preparation enabled and columns 200
    Then the process succeeds
    And stdout contains "Preparation steps: 1"
    And mock command "no terminal paginate" was sent
    And command payload contains line "PAGING=OFF" exactly 1 times

  Scenario: RC-064 SONiC shell preparation does not modify the shell environment
    Given a vendor SSH fixture "sonic"
    When I execute vendor "sonic" with preparation enabled and columns 200
    Then the process succeeds
    And stdout contains "Preparation steps: 0"
    And command payload contains line "PAGING=N/A" exactly 1 times
    And command payload contains line "WIDTH=PTY" exactly 1 times

  Scenario: RC-065 Explicit vendor does not imply automatic preparation
    Given a vendor SSH fixture "eos"
    When I execute vendor "eos" with preparation disabled and columns 200
    Then the process succeeds
    And mock command "terminal length 0" was not sent
    And command payload contains line "PAGING=ON" exactly 1 times

  Scenario: RC-066 Device rejection prevents the application command
    Given a vendor SSH fixture "eos-rejected"
    When I execute vendor "eos" with preparation enabled and columns 200
    Then the process fails
    And stdout contains "Preparation outcome: DeviceRejected"
    And stderr contains "% Invalid input detected"
    And mock command "show vendor status" was not sent

  Scenario: RC-067 Configuration mode is refused before a terminal command
    Given a vendor SSH fixture "eos-config"
    When I execute vendor "eos" with preparation enabled and columns 200
    Then the process fails
    And stderr contains "requires EXEC mode"
    And mock command "terminal length 0" was not sent
    And mock command "show vendor status" was not sent

  Scenario: RC-068 Invalid IOS width prevents all preparation commands
    Given a vendor SSH fixture "ios"
    When I execute vendor "ios" with preparation enabled and columns 600
    Then the process fails
    And stderr contains "CLI width must be 40..=511"
    And mock command "terminal length 0" was not sent
    And mock command "show vendor status" was not sent

  Scenario: RC-069 Preparation timeout prevents the application command
    Given a vendor SSH fixture "eos-timeout"
    When I execute vendor "eos" with preparation enabled and columns 200
    Then the process fails
    And stdout contains "Preparation outcome: CommandFailed"
    And stdout contains "DeadlineExceeded"
    And mock command "show vendor status" was not sent
