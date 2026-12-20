@gui @workspace
Feature: Live Desktop Automation Bridge Workflows
  As a CNC Machinist
  I want an external automation agent connected to my running desktop workspace to inspect project state, author reversible setup edits, trigger background toolpath generation and stock simulation, and respect read-only protection
  So that I can collaborate safely with automation agents directly inside my live desktop session

  Scenario: An external automation agent inspects the live desktop project and workspace state through the running automation server
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    And the local automation server is configured for local mode
    And the local automation server is running
    When I connect 1 external automation agent to the running automation server
    And the connected automation agent queries live workspace state and project details
    Then the live automation query returns the open project setup, operation, and active viewport focus
    And the desktop workspace remains responsive with stable layout

  Scenario: An external automation agent creates a setup operation, fixture, and keep-out region on the live workspace
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And the local automation server is configured for local mode
    And the local automation server is running
    And the local automation server has 1 active connection
    When the connected automation agent adds a setup operation, fixture, and keep-out region on the live workspace
    Then the live desktop workspace increments operation, fixture, and keep-out counts by 1

  Scenario: An external automation agent invokes live workspace undo and redo to revert and re-apply authored setup items
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And the local automation server is configured for local mode
    And the local automation server is running
    And the local automation server has 1 active connection
    And the connected automation agent has added a setup operation, fixture, and keep-out region on the live workspace
    When the connected automation agent invokes live workspace undo and redo
    Then live workspace undo restores baseline item counts and redo re-applies the added items

  Scenario: An external automation agent triggers background toolpath generation and stock simulation on the live desktop workspace
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    And the local automation server is configured for local mode
    And the local automation server is running
    When I connect 1 external automation agent to the running automation server
    And the connected automation agent runs live toolpath generation and stock simulation
    Then the background toolpath generation produces cutting segments and stock simulation reports positive removed volume and cycle time

  Scenario: Enabling read-only mode on the local automation server blocks modifying requests while keeping inspection and status bar indicators working
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And the local automation server is configured for local-read-only mode
    And the local automation server is running
    When I connect 1 external automation agent to the running automation server
    And the connected automation agent attempts both read-only inspection and a modifying edit
    Then the read-only inspection succeeds while the modifying edit is rejected without changing the open project
    And the bottom status bar displays 1 active connection
