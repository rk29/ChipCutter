@project
Feature: Built-In Sample Gallery Extensions, Starter Mode, and Slug Resolution
  As a CNC Machinist
  I want every extended Welcome Gallery built-in sample to open, validate with zero errors or warnings, and generate non-empty toolpaths, and I want empty starter mode, documented sample aliases, and unknown slug rejections to behave reliably across workflows
  So that new nesting, patterning, vertical-wall, STL 2.5D, and tilted-WCS examples work out of the box

  Scenario Outline: Opening and generating the <sample> built-in gallery sample validates and produces non-empty toolpaths
    Given the built-in sample project catalog is available
    When I open the <sample> built-in gallery sample project
    And I generate toolpaths for the opened built-in sample projects
    Then the opened built-in gallery sample validates with zero errors and zero warnings
    And every opened built-in sample project produces non-empty toolpaths with zero generation errors

    Examples:
      | sample                       |
      | sheet-nesting-shared-tabs    |
      | mirrored-pair-brackets       |
      | batch-rectangular-array      |
      | polar-radial-array           |
      | vertical-wall-bar-rounding   |
      | stl-prismatic-25d            |
      | multi-feature-bracket-tilted |

  Scenario: Opening a built-in gallery sample in empty starter mode preserves setup and stock with zero operations
    Given the built-in sample project catalog is available
    When I open the vertical-wall-bar-rounding built-in gallery sample in empty starter mode
    Then the opened empty starter sample preserves its setup and stock with zero operations
    And the opened built-in gallery sample validates with zero errors and zero warnings

  Scenario: Opening a built-in gallery sample by a documented alias resolves its canonical catalog project
    Given the built-in sample project catalog is available
    When I open the vertical-wall-bar-rounding built-in gallery sample by its documented alias
    Then the opened alias sample matches the canonical vertical-wall-bar-rounding catalog entry

  Scenario: Opening a built-in sample with an unrecognized slug is rejected
    Given the built-in sample project catalog is available
    When I attempt to open a built-in sample with an invalid slug
    Then opening the invalid sample slug reports an unrecognized sample error
