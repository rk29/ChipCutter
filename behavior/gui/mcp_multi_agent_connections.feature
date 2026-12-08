@gui @workspace
Feature: Multi-Agent Status Bar Active Connection Counts
  As a CNC Machinist
  I want the persistent bottom status bar to accurately track zero, one, or multiple concurrent connected automation agents
  So that I can see at a glance how many external automation tools are attached to my live desktop workspace

  @ignore
  Scenario: Starting the local automation server reports zero active connections in the bottom status bar
    Given an open desktop workspace
    And the local automation server is configured for local mode
    When I click the bottom status bar automation control
    Then the bottom status bar displays 0 active connections

  @ignore
  Scenario: Connecting multiple concurrent automation agents updates the bottom status bar from singular to plural active connections
    Given an open desktop workspace
    And the local automation server is configured for local mode
    And the local automation server is running
    When I connect 1 external automation agent to the running automation server
    Then the bottom status bar displays 1 active connection
    When I connect 1 external automation agent to the running automation server
    Then the bottom status bar displays 2 active connections
    And the bottom status bar displays a plural multi-agent indicator with sanitized details for all connected agents and stable layout

  @ignore
  Scenario: Disconnecting connected automation agents decrements the active connection count back to listening
    Given an open desktop workspace
    And the local automation server is configured for local mode
    And the local automation server is running
    And the local automation server has 2 active connections
    When I disconnect 1 connected automation agent
    Then the bottom status bar displays 1 active connection
    When I disconnect 1 connected automation agent
    Then the bottom status bar displays 0 active connections
