@project @machine
Feature: Machine Setup Library Commands, Project Copy Isolation, and Load-Time Drift Re-Sync
  As a CNC Machinist
  I want global tools, custom machines, and custom post-processor profiles managed through typed library commands that protect built-in presets, keep saved projects isolated from later global library edits, and offer explicit load-time drift re-sync or retention
  So that shop library edits never corrupt existing projects or built-in presets

  Scenario Outline: Typed machine setup library command creates a custom <catalog> entry
    Given an isolated machine setup library workspace
    When I create a custom <catalog> entry via machine setup library commands
    Then the custom <catalog> entry is persisted in the machine setup library

    Examples:
      | catalog      |
      | global-tool  |
      | user-machine |
      | user-post    |

  Scenario Outline: Typed machine setup library command rejects mutating a built-in <catalog> entry
    Given an isolated machine setup library workspace
    When I attempt to mutate a built-in <catalog> entry via machine setup library commands
    Then the machine setup library rejects the <catalog> mutation as read-only

    Examples:
      | catalog      |
      | global-tool  |
      | user-machine |
      | user-post    |

  Scenario Outline: Typed machine setup library command deletes an existing custom <catalog> entry
    Given an isolated machine setup library workspace
    And a custom <catalog> entry exists in the machine setup library
    When I delete the custom <catalog> entry via machine setup library commands
    Then the custom <catalog> entry is absent from the machine setup library

    Examples:
      | catalog      |
      | global-tool  |
      | user-machine |
      | user-post    |

  Scenario: Editing a custom global tool preserves existing project-embedded tool dimensions
    Given a variable "orig_dia" with an arbitrary value between 4.0 and 6.0
    And a variable "new_dia" with an arbitrary value between 7.0 and 10.0
    And a saved project embedding a custom tool of diameter $orig_dia mm
    When I update the custom tool diameter in the global tool library to $new_dia mm
    Then reopening the project preserves its embedded tool diameter of $orig_dia mm

  Scenario: Opening a drifted project on desktop prompts to re-sync and updates project values on confirmation
    Given a variable "orig_dia" with an arbitrary value between 4.0 and 6.0
    And a variable "new_dia" with an arbitrary value between 7.0 and 10.0
    And a saved project embedding a custom tool of diameter $orig_dia mm
    And the global tool library has updated that custom tool diameter to $new_dia mm
    When I open the project on desktop and confirm Re-Sync from Machine Setup
    Then the loaded desktop project tool diameter equals $new_dia mm
    And the dependent desktop operation is marked out of date

  Scenario: Undoing a desktop machine setup drift re-sync restores the saved project tool diameter
    Given a variable "orig_dia" with an arbitrary value between 4.0 and 6.0
    And a variable "new_dia" with an arbitrary value between 7.0 and 10.0
    And a saved project embedding a custom tool of diameter $orig_dia mm
    And the global tool library has updated that custom tool diameter to $new_dia mm
    And the desktop project has been re-synced from Machine Setup on load
    When I invoke desktop Undo after drift re-sync
    Then the loaded desktop project tool diameter equals $orig_dia mm

  Scenario: Opening a drifted project on desktop and choosing Keep Project Values leaves the project untouched
    Given a variable "orig_dia" with an arbitrary value between 4.0 and 6.0
    And a variable "new_dia" with an arbitrary value between 7.0 and 10.0
    And a saved project embedding a custom tool of diameter $orig_dia mm
    And the global tool library has updated that custom tool diameter to $new_dia mm
    When I open the project on desktop and choose Keep Project Values
    Then the loaded desktop project tool diameter equals $orig_dia mm
    And the loaded desktop project has 0 pending edit history entries

  Scenario: Inspecting a drifted project reports machine setup drift without modifying the project
    Given a variable "orig_dia" with an arbitrary value between 4.0 and 6.0
    And a variable "new_dia" with an arbitrary value between 7.0 and 10.0
    And a saved project embedding a custom tool of diameter $orig_dia mm
    And the global tool library has updated that custom tool diameter to $new_dia mm
    When I inspect the drifted project for machine setup drift
    Then the non-destructive drift report identifies the drifted custom tool
    And the project on disk retains its embedded tool diameter of $orig_dia mm
