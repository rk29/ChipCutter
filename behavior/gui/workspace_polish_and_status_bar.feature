@gui @workspace
Feature: Workspace Polish, Sample Gallery Previews, Camera Framing, and Status Bar Automation Control
  As a CNC Machinist
  I want the Sample Projects Gallery to display crisp preview thumbnails stably, opening projects to frame the full workspace cleanly, and the bottom status bar to toggle the local automation server safely
  So that I can browse samples visually, inspect newly opened setups immediately, and control local automation without risking unauthenticated network exposure

  @ignore
  Scenario: Sample Projects Gallery displays preview thumbnails for every built-in sample while keeping dialog dimensions stable across filters
    Given the Sample Projects Gallery dialog is open in the desktop workspace
    When I filter the Sample Projects Gallery across categories and search terms
    Then every built-in sample card displays a non-empty preview thumbnail
    And the Sample Projects Gallery dialog maintains stable outer dimensions without layout drift

  @ignore
  Scenario: Opening a project or built-in sample resets the 3D viewport camera to an isometric view fitted to the model, stock, and enabled fixtures
    Given a desktop workspace whose 3D viewport camera has been orbited, panned, and zoomed away from the default view
    When I open a project file or built-in sample containing a part model, raw stock, and enabled fixtures
    Then the 3D viewport camera resets to an isometric view framing the model, raw stock, and enabled fixtures without carrying over the prior view

  @ignore
  Scenario: Clicking the bottom status bar automation control toggles the local automation server cleanly while keeping status bar layout stable
    Given an open desktop workspace configured for local loopback access to the local automation server
    When I click the bottom status bar automation control to start and then stop the local automation server
    Then the local automation server starts and stops cleanly with matching status bar indicators
    And the bottom status bar maintains a stable height and layout across active and idle states

  @ignore
  Scenario: Clicking the bottom status bar automation control in network mode without an access token opens server settings instead of starting unauthenticated
    Given an open desktop workspace configured for network access to the local automation server without an access token
    When I click the bottom status bar automation control to start the local automation server
    Then the local automation server remains stopped instead of listening unauthenticated on the network
    And the desktop workspace opens the automation server settings panel so an access token can be configured
