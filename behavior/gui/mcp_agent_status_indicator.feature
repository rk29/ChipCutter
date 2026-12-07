@gui @workspace
Feature: Status Bar Connected Automation Agent Indicator
  As a CNC Machinist
  I want the persistent bottom status bar to distinguish clearly between stopped, listening, and active connected automation agent states with sanitized client details
  So that I always know when an external automation agent is connected to my live desktop workspace without risking credential exposure

  Scenario: Starting the local automation server shows a listening status bar indicator with zero connected agents until an agent connects
    Given an open desktop workspace
    And the local automation server is configured for local mode
    When I click the bottom status bar automation control
    Then the bottom status bar displays the local automation server in listening state with zero connected agents

  Scenario: Connecting an automation agent updates the bottom status bar to indicate an active agent with sanitized client details
    Given an open desktop workspace
    And the local automation server is configured for local mode
    And the local automation server is running
    When an external automation agent connects to the running automation server
    Then the bottom status bar displays an active connected-agent indicator with sanitized client details and stable layout

  Scenario: Disconnecting an automation agent or letting an idle session expire reverts the bottom status bar to listening while keeping the server running
    Given an open desktop workspace
    And the local automation server is running
    And an external automation agent is connected
    When the connected automation agent disconnects or its idle session expires
    Then the bottom status bar reverts to the listening indicator with zero connected agents while the automation server remains running

  Scenario: Network-bound automation server with an active connected agent never exposes the access token in the status bar indicator or hover details
    Given an open desktop workspace
    And the local automation server is configured for authenticated network mode
    And the local automation server is running
    When an external automation agent connects to the running automation server
    Then the bottom status bar shows an active authenticated connected-agent indicator without exposing the access token in its label or details
