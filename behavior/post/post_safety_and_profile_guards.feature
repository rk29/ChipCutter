@post @safety @gcode
Feature: Post-Processor Safety and Built-In Profile Guards
  As a CNC Machinist
  I want built-in post-processor profiles to stay read-only and G-code posting and command-line builds to reject unsafe inputs or simulated crashes
  So that corrupted profiles, empty jobs, or unverified crashes never reach my CNC machine

  Scenario: Attempting to modify, delete, or overwrite a built-in post-processor profile is rejected
    Given a built-in read-only post-processor profile
    When I attempt to modify, delete, or overwrite the built-in profile
    Then direct modification, deletion, and overwriting of the built-in profile are rejected

  Scenario: Cloning a built-in post-processor profile creates an editable custom profile that persists updates
    Given a built-in read-only post-processor profile
    When I clone the built-in profile to a custom profile and update its settings
    Then the cloned custom profile persists its updated settings

  Scenario: Deleting a cloned custom post-processor profile removes it from the profile catalog
    Given a cloned custom post-processor profile
    When I delete the custom post-processor profile
    Then the deleted custom post-processor profile is no longer listed

  Scenario: G-code posting rejects an empty setup with zero operations
    Given a 3-axis setup with rectangular-box stock
    When I attempt to post G-code for the setup
    Then G-code posting rejects with empty-setup error

  Scenario: G-code posting rejects a post-processor profile containing injected control characters
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a custom post-processor profile with injected control characters in the header
    When I generate toolpaths for the setup
    And I attempt to post G-code for the setup
    Then G-code posting rejects with unsafe-control-characters error

  Scenario: Command-line build blocks G-code export when pre-post stock simulation detects a critical crash
    Given a prismatic-block 3D model
    And a 3-axis setup with exact-model-box stock
    And a facing operation with a flat-endmill cutter
    And a configured over-tolerance-part-gouge fault
    When I run command-line build for the project
    Then the command-line build fails and writes no G-code files to the output directory
