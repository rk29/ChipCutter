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

  Scenario: An external automation agent invokes live workspace undo to revert authored setup items
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And the local automation server is configured for local mode
    And the local automation server is running
    And the local automation server has 1 active connection
    And the connected automation agent has added a setup operation, fixture, and keep-out region on the live workspace
    When the connected automation agent invokes live workspace undo
    Then live workspace setup counts match the baseline before authoring

  Scenario: An external automation agent invokes live workspace redo to re-apply undone setup items
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And the local automation server is configured for local mode
    And the local automation server is running
    And the local automation server has 1 active connection
    And the connected automation agent has added a setup operation, fixture, and keep-out region on the live workspace
    And the connected automation agent has undone the authored live workspace edits
    When the connected automation agent invokes live workspace redo
    Then live workspace setup counts include the re-applied operation, fixture, and keep-out region

  Scenario: An external automation agent triggers background toolpath generation and stock simulation on the live desktop workspace
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    And the local automation server is configured for local mode
    And the local automation server is running
    And the local automation server has 1 active connection
    When the connected automation agent runs live toolpath generation and stock simulation
    Then the background toolpath generation produces cutting segments
    And stock simulation reports positive removed volume and cycle time

  Scenario: Enabling read-only mode on the local automation server allows live workspace inspection
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And the local automation server is configured for local-read-only mode
    And the local automation server is running
    And the local automation server has 1 active connection
    When the connected automation agent runs a read-only inspection probe on the live workspace
    Then the read-only live workspace inspection succeeds
    And the bottom status bar displays 1 active connection

  Scenario: Enabling read-only mode on the local automation server blocks modifying requests without changing the open project
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And the local automation server is configured for local-read-only mode
    And the local automation server is running
    And the local automation server has 1 active connection
    When the connected automation agent attempts a modifying edit on the read-only live workspace
    Then the read-only policy rejects modifying live workspace requests
    And the open project and edit history remain unchanged
    And the bottom status bar displays 1 active connection
