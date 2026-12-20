@gui @workspace
Feature: Workspace Polish, Sample Gallery Previews, Camera Framing, and Status Bar Automation Control
  As a CNC Machinist
  I want the Sample Projects Gallery to display crisp preview thumbnails stably, opening projects to frame the full workspace cleanly, and the bottom status bar to toggle the local automation server safely
  So that I can browse samples visually, inspect newly opened setups immediately, and control local automation without risking unauthenticated network exposure

  Scenario Outline: Sample Projects Gallery displays preview thumbnails and maintains stable dimensions during <filter_action>
    Given an open desktop workspace
    And the Sample Projects Gallery dialog is open
    When I update the Sample Projects Gallery filter by <filter_action>
    Then every built-in sample card displays a non-empty preview thumbnail
    And the Sample Projects Gallery dialog maintains stable outer dimensions without layout drift

    Examples:
      | filter_action              |
      | switching-category-filters |
      | entering-search-query      |
      | clearing-filter            |

  Scenario: Opening a project or built-in sample resets the 3D viewport camera to an isometric view fitted to the model, stock, and enabled fixtures
    Given an open desktop workspace
    And the 3D viewport camera has been orbited, panned, and zoomed away from the default view
    When I open a project file or built-in sample containing a part model, raw stock, and enabled fixtures
    Then the 3D viewport camera resets to an isometric view without carrying over the prior view
    And the 3D viewport camera frames the model, raw stock, and enabled fixtures

  Scenario: Clicking the bottom status bar automation control starts the stopped local automation server with stable layout
    Given an open desktop workspace
    And the local automation server is configured for local mode
    When I click the bottom status bar automation control
    Then the bottom status bar displays the listening local automation server indicator
    And the bottom status bar maintains a stable height within 1 px across rendered frames

  Scenario: Clicking the bottom status bar automation control stops a running local automation server with stable layout
    Given an open desktop workspace
    And the local automation server is configured for local mode
    And the local automation server is running
    When I click the bottom status bar automation control
    Then the bottom status bar displays the stopped automation server indicator
    And the bottom status bar maintains a stable height within 1 px across rendered frames

  Scenario: Clicking the bottom status bar automation control in network mode without an access token opens server settings instead of starting unauthenticated
    Given an open desktop workspace
    And the local automation server is configured for unauthenticated-network mode
    When I click the bottom status bar automation control
    Then the local automation server remains stopped instead of listening unauthenticated on the network
    And the desktop workspace opens the automation server settings panel so an access token can be configured
