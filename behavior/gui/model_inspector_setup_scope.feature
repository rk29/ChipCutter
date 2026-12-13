@gui @inspector
Feature: Model Properties and Setup Properties Inspector Scope Separation
  As a CNC Machinist
  I want the Model Properties inspector to show only project-level model settings while the Setup Properties inspector exclusively hosts setup-scoped part orientation and placement controls
  So that I never accidentally edit a setup-specific orientation on a shared project model or lose access to legacy pose migration

  @ignore
  Scenario: Model Properties inspector displays project-level model settings and omits setup-scoped orientation and placement controls
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I inspect the Model Properties inspector for the selected model
    Then the Model Properties inspector shows model details, role, import units, and uniform scale controls
    And the Model Properties inspector omits setup-scoped orientation and placement controls

  @ignore
  Scenario: Setup Properties inspector hosts setup-scoped orientation and placement controls and migrates a saved legacy model pose without altering other setups
    Given an open desktop workspace
    And the workspace contains a legacy project with a saved model pose and two setups
    When I inspect the Setup Properties inspector for Setup 1
    And I apply legacy pose migration to Setup 1
    Then the Setup Properties inspector displays setup-scoped orientation and placement controls for the active setup
    And migrating the legacy model pose copies the saved orientation and placement into Setup 1 without altering Setup 2
