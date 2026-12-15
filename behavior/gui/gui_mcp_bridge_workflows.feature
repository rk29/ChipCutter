@gui @workspace
Feature: Live Desktop Automation Bridge Workflows
  As a CNC Machinist
  I want an external automation agent connected to my running desktop workspace to inspect project state, author reversible setup edits, trigger background toolpath generation and stock simulation, and respect read-only protection
  So that I can collaborate safely with automation agents directly inside my live desktop session

  @ignore
  Scenario: An external automation agent inspects the live desktop project and workspace state through the running automation server
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    And the local automation server is configured for local mode
    And the local automation server is running
    When I connect 1 external automation agent to the running automation server
    And the connected automation agent queries live workspace state and project details
    Then the live automation query returns the open project setup, operation, and active viewport focus
    And the desktop workspace remains responsive with stable layout

  @ignore
  Scenario: An external automation agent creates and edits setups, operations, fixtures, and keep-out regions on the live workspace with Undo and Redo
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And the local automation server is configured for local mode
    And the local automation server is running
    When I connect 1 external automation agent to the running automation server
    And the connected automation agent adds a setup operation, fixture, and keep-out region on the live workspace
    And the connected automation agent invokes live workspace undo and redo
    Then the live desktop workspace reflects the added setup items cleanly and restores prior state across undo and redo

  @ignore
  Scenario: An external automation agent triggers background toolpath generation and stock simulation on the live desktop workspace
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    And the local automation server is configured for local mode
    And the local automation server is running
    When I connect 1 external automation agent to the running automation server
    And the connected automation agent runs live toolpath generation and stock simulation
    Then the background toolpath generation and stock simulation complete on the desktop workspace and report valid cutting results

  @ignore
  Scenario: Enabling read-only mode on the local automation server blocks modifying requests while keeping inspection and status bar indicators working
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And the local automation server is configured for local-read-only mode
    And the local automation server is running
    When I connect 1 external automation agent to the running automation server
    And the connected automation agent attempts both read-only inspection and a modifying edit
    Then the read-only inspection succeeds while the modifying edit is rejected without changing the open project
    And the bottom status bar displays 1 active connection
