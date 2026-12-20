@gui @workspace
Feature: Multi-Agent Status Bar Active Connection Counts
  As a CNC Machinist
  I want the persistent bottom status bar to accurately track zero, one, or multiple concurrent connected automation agents
  So that I can see at a glance how many external automation tools are attached to my live desktop workspace

  Scenario: Starting the local automation server reports zero active connections in the bottom status bar
    Given an open desktop workspace
    And the local automation server is configured for local mode
    When I click the bottom status bar automation control
    Then the bottom status bar displays 0 active connections

  Scenario: Connecting a second concurrent automation agent updates the bottom status bar to plural active connections
    Given an open desktop workspace
    And the local automation server is configured for local mode
    And the local automation server is running
    And the local automation server has 1 active connection
    When I connect 1 external automation agent to the running automation server
    Then the bottom status bar displays 2 active connections
    And the connected-agent details are sanitized with stable layout

  Scenario: Disconnecting one of two connected automation agents decrements the bottom status bar to a singular active connection
    Given an open desktop workspace
    And the local automation server is configured for local mode
    And the local automation server is running
    And the local automation server has 2 active connections
    When I disconnect 1 connected automation agent
    Then the bottom status bar displays 1 active connection

  Scenario: Disconnecting the last connected automation agent decrements the bottom status bar back to zero active connections
    Given an open desktop workspace
    And the local automation server is configured for local mode
    And the local automation server is running
    And the local automation server has 1 active connection
    When I disconnect 1 connected automation agent
    Then the bottom status bar displays 0 active connections
