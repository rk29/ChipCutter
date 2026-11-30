@gui @browser
Feature: Project Browser Controls, Inline Renaming, and Context Menus
  As a CNC Machinist
  I want Project Browser row controls to stay stationary on hover with Delete safely isolated, inline renaming to commit or cancel cleanly, and context menu actions to support Undo
  So that I can manage operations, keep-out regions, setups, fixtures, and tools in the Project Browser safely and efficiently

  Scenario: Hovering over a hidden operation's visibility or suppression control keeps it stationary and prevents Delete from appearing under the cursor
    Given an open project containing a hidden operation in the Project Browser
    When I move the pointer directly over the hidden operation's visibility control and click to toggle visibility
    Then the operation's visibility and suppression controls remain stationary on hover with Delete and Duplicate positioned strictly to the left
    And clicking the visibility slot toggles the operation's visibility without deleting or duplicating it

  Scenario: Hovering over keep-out and setup rows in the Project Browser keeps status controls stationary and places Delete leftmost
    Given an open project containing a keep-out region and setups in the Project Browser
    When I hover over the keep-out region's suppression control and compare single-setup versus multi-setup hover actions
    Then the keep-out suppression control stays stationary on hover with Delete leftmost and toggles suppression without deleting the keep-out region
    And adding a second setup keeps the setup action controls stationary while placing the Delete control leftmost

  Scenario: Renaming an item inline in the Project Browser commits on Enter, cancels on Escape, and supports atomic Undo
    Given an open project containing a named operation in the Project Browser
    When I start inline renaming on the operation, cancel with Escape, and then commit a new name with Enter and invoke Undo
    Then canceling inline rename preserves the original operation name, committing with Enter applies the new name, and Undo restores the original name

  Scenario: Project Browser context menu actions apply or suppress keep-out regions, duplicate setups and fixtures, and sync tools from the machine library with Undo
    Given an open project in the Project Browser with a keep-out region, embedded tool, setup, fixture, sketch, and up-to-date operation
    When I run the Project Browser context menu actions for keep-out regions, setups, fixtures, tools, and tree expansion
    Then each context menu action updates the project, marks affected operations as out of date, collapses and expands tree children, and reverts cleanly on Undo
