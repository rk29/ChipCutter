@gui @workspace
Feature: Workspace Polish, Sample Gallery Previews, Camera Framing, and Status Bar Automation Control
  As a CNC Machinist
  I want the Sample Projects Gallery to display crisp preview thumbnails stably, opening projects to frame the full workspace cleanly, and the bottom status bar to toggle the local automation server safely
  So that I can browse samples visually, inspect newly opened setups immediately, and control local automation without risking unauthenticated network exposure

  Scenario: Sample Projects Gallery displays preview thumbnails for every built-in sample while keeping dialog dimensions stable across filters
    Given an open desktop workspace
    When I open the Sample Projects Gallery dialog
    And I update the Sample Projects Gallery filter by switching category filters
    And I update the Sample Projects Gallery filter by entering a search query
    And I update the Sample Projects Gallery filter by clearing the filter
    Then every built-in sample card displays a non-empty preview thumbnail
    And the Sample Projects Gallery dialog maintains stable outer dimensions without layout drift

  Scenario: Opening a project or built-in sample resets the 3D viewport camera to an isometric view fitted to the model, stock, and enabled fixtures
    Given an open desktop workspace
    And the 3D viewport camera has been orbited, panned, and zoomed away from the default view
    When I open a project file or built-in sample containing a part model, raw stock, and enabled fixtures
    Then the 3D viewport camera resets to an isometric view without carrying over the prior view
    And the 3D viewport camera frames the model, raw stock, and enabled fixtures

  Scenario: Clicking the bottom status bar automation control toggles the local automation server cleanly while keeping status bar layout stable
    Given an open desktop workspace
    And the local automation server is configured for local mode
    When I click the bottom status bar automation control
    And I click the bottom status bar automation control
    Then the local automation server starts and stops cleanly with matching status bar indicators
    And the bottom status bar maintains a stable height and layout across active and idle states

  Scenario: Clicking the bottom status bar automation control in network mode without an access token opens server settings instead of starting unauthenticated
    Given an open desktop workspace
    And the local automation server is configured for unauthenticated network mode
    When I click the bottom status bar automation control
    Then the local automation server remains stopped instead of listening unauthenticated on the network
    And the desktop workspace opens the automation server settings panel so an access token can be configured
